//! TOML config: embedded defaults, then the user's config.toml, then the layout file; validated before the UI starts.
use crate::action::{Keymap, ModKey};
use crate::layout::{Node, OneOrMany};
use anyhow::{Context, Result, bail};
use ratatui::style::Style;
use ratatui_themes::ThemeName;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const DEFAULT: &str = include_str!("../../../config/default.toml");
pub const PROJECT_FILE: &str = ".tui-workspace.toml";

const SAMPLE: &str = r#"shell = ["C:/Program Files/Git/bin/bash.exe", "--login", "-i"]   # or "pwsh", "/bin/zsh", ...

[layout]
split = "horizontal"
children = [
  { size = 40, split = "vertical", children = [
    { size = 50, name = "run", cmd = "echo hello" },
    { size = 50, name = "shell" },
  ] },
  { size = 60, name = "claude", cmd = "claude" },
]"#;

/// The focused panel's look in Mod mode; drawn by the frontend's `anim`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Animation {
    #[default]
    Pulse,
    Running,
    Rainbow,
    Dim,
    None,
}

impl Animation {
    const ALL: [(Animation, &str); 5] = [
        (Animation::Pulse, "pulse"),
        (Animation::Running, "running"),
        (Animation::Rainbow, "rainbow"),
        (Animation::Dim, "dim"),
        (Animation::None, "none"),
    ];

    fn index(self) -> usize {
        Self::ALL.iter().position(|(a, _)| *a == self).unwrap_or(0)
    }

    /// Name as written in the TOML.
    pub fn name(self) -> &'static str {
        Self::ALL[self.index()].1
    }

    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()].0
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMod {
    key: String,
    sticky: bool,
    animation: Animation,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    theme: ThemeName,
    scrollback: usize,
    #[serde(rename = "mod")]
    mod_: RawMod,
    keys: HashMap<String, OneOrMany>,
    #[serde(default)]
    theme_overrides: HashMap<String, Style>,
    shell: Option<OneOrMany>,
    layout: Node,
}

/// How to start one panel.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneSpec {
    pub name: Option<String>,
    /// Program and arguments.
    pub shell: Vec<String>,
    /// Typed into the shell at start.
    pub cmd: Option<String>,
    pub cwd: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub theme: ThemeName,
    pub theme_overrides: HashMap<String, Style>,
    pub scrollback: usize,
    pub mod_key: ModKey,
    pub sticky: bool,
    pub animation: Animation,
    pub keymap: Keymap,
    pub layout: Node,
    shell: Option<Vec<String>>,
    /// Relative `cwd`s start here: the layout file's folder.
    base: PathBuf,
    /// Where panels without a `cwd` start: the folder the app was started in.
    start: PathBuf,
}

/// `$XDG_CONFIG_HOME/tui-workspace`, falling back to `~/.config/tui-workspace`.
pub fn user_dir() -> Option<PathBuf> {
    let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME").or_else(|| var("USERPROFILE"))?.join(".config")))?;
    Some(base.join("tui-workspace"))
}

/// Tables merge recursively; any other value in `over` replaces the one in `base`.
fn merge(base: &mut toml::Table, over: toml::Table) {
    for (k, v) in over {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(b)), toml::Value::Table(o)) => merge(b, o),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

fn read(p: &Path) -> Result<toml::Table> {
    let text = std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?;
    text.parse().with_context(|| p.display().to_string())
}

impl Config {
    /// `name`: a user layout asked for on the command line. Otherwise the project file in `start`,
    /// then the layout named in the user's config.toml.
    pub fn load(start: &Path, user: Option<&Path>, name: Option<&str>) -> Result<Self> {
        let mut table: toml::Table = DEFAULT.parse().context("built-in default config")?;
        let mut named = name.map(str::to_string);
        let user_cfg = user.map(|d| d.join("config.toml")).filter(|p| p.is_file());
        if let Some(p) = &user_cfg {
            let mut t = read(p)?;
            match t.remove("layout") {
                None => {}
                // The command line and the project file win over this one.
                Some(toml::Value::String(s)) => named = named.or_else(|| (!start.join(PROJECT_FILE).is_file()).then_some(s)),
                Some(_) => bail!("{}: `layout` is the name of a file in layouts/, not a table", p.display()),
            }
            merge(&mut table, t);
        }
        let layout_file = |n: &str| user.map(|d| d.join("layouts").join(format!("{n}.toml")));
        let file = match &named {
            Some(n) => layout_file(n).context("no home folder to look for layouts in")?,
            None => start.join(PROJECT_FILE),
        };
        if !file.is_file() {
            let mut msg = format!("no layout found. Checked:\n  {}\n", file.display());
            if named.is_none() && let Some(u) = user {
                msg += &format!("  `layout = \"<name>\"` in {}\n", u.join("config.toml").display());
            }
            bail!("{msg}\nSample {PROJECT_FILE}:\n\n{SAMPLE}\n");
        }
        merge(&mut table, read(&file)?);
        Self::from_table(table, file.parent().unwrap_or(start), start).with_context(|| file.display().to_string())
    }

    fn from_table(table: toml::Table, base: &Path, start: &Path) -> Result<Self> {
        if !matches!(table.get("layout"), Some(toml::Value::Table(_))) {
            bail!("needs a [layout] table");
        }
        let raw: Raw = table.try_into()?;
        raw.layout.validate().context("[layout]")?;
        if let Some(r) = raw.theme_overrides.keys().find(|r| !crate::theme::ROLES.contains(&r.as_str())) {
            bail!("unknown theme role {r:?}; roles: {}", crate::theme::ROLES.join(", "));
        }
        let cfg = Self {
            theme: raw.theme,
            theme_overrides: raw.theme_overrides,
            scrollback: raw.scrollback,
            mod_key: ModKey::parse(&raw.mod_.key).context("[mod] key")?,
            sticky: raw.mod_.sticky,
            animation: raw.mod_.animation,
            keymap: Keymap::new(&raw.keys.into_iter().map(|(k, v)| (k, v.into())).collect())?,
            layout: raw.layout,
            shell: raw.shell.map(Into::into),
            base: base.to_path_buf(),
            start: start.to_path_buf(),
        };
        for p in cfg.layout.panels() {
            let s = cfg.spec(p).with_context(|| format!("panel {:?}", p.name.as_deref().unwrap_or("(no name)")))?;
            if !s.cwd.is_dir() {
                bail!("panel {:?}: cwd {} is not a folder", s.name.unwrap_or_default(), s.cwd.display());
            }
        }
        Ok(cfg)
    }

    /// How to start the panel `n`; an error when neither it nor the file sets a shell.
    pub fn spec(&self, n: &Node) -> Result<PaneSpec> {
        let shell = n.shell.clone().map(Into::into).or_else(|| self.shell.clone()).unwrap_or_default();
        if shell.first().is_none_or(String::is_empty) {
            bail!("no shell: set `shell = \"...\"` at the top of the file or on the panel");
        }
        let cwd = n.cwd.as_ref().map_or_else(|| self.start.clone(), |c| self.base.join(c));
        Ok(PaneSpec { name: n.name.clone(), shell, cmd: n.cmd.clone().filter(|c| !c.is_empty()), cwd })
    }

    /// For tests: a layout file's text on top of the defaults.
    pub fn from_text(text: &str, start: &Path) -> Result<Self> {
        let mut table: toml::Table = DEFAULT.parse()?;
        merge(&mut table, text.parse()?);
        Self::from_table(table, start, start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Result<Config> {
        Config::from_text(s, &std::env::temp_dir())
    }

    #[test]
    fn sample_and_defaults() {
        let c = text(SAMPLE).unwrap();
        assert_eq!((c.animation, c.sticky, c.mod_key.label()), (Animation::Pulse, false, "ctrl+shift".to_string()));
        let specs: Vec<_> = c.layout.panels().into_iter().map(|p| c.spec(p).unwrap()).collect();
        assert_eq!(specs.len(), 3);
        assert_eq!((specs[2].cmd.as_deref(), specs[1].cmd.as_deref()), (Some("claude"), None));
        assert_eq!(specs[0].shell[1..], ["--login", "-i"]);
    }

    #[test]
    fn overrides_and_errors() {
        let c = text("shell = \"a\"\n[mod]\nanimation = \"dim\"\n[keys]\nquit = \"Q\"\n[layout]\nshell = [\"b\", \"-x\"]").unwrap();
        assert_eq!(c.animation, Animation::Dim);
        assert_eq!(c.spec(&c.layout).unwrap().shell, ["b", "-x"], "the panel's shell wins");
        assert_eq!(c.keymap.keys_for(crate::action::Action::Quit), ["Q"]);
        for (bad, why) in [
            ("[layout]\nname = \"a\"", "no shell"),
            ("shell = \"a\"", "[layout]"),
            ("shell = \"a\"\ntypo = 1\n[layout]", "typo"),
            ("shell = \"a\"\n[layout]\ncmds = \"x\"", "cmds"),
            ("shell = \"a\"\n[mod]\nanimation = \"spin\"\n[layout]", "spin"),
            ("shell = \"a\"\n[mod]\nkey = \"hyper\"\n[layout]", "hyper"),
            ("shell = \"a\"\n[theme_overrides]\nx = {}\n[layout]", "theme role"),
            ("shell = \"a\"\n[layout]\ncwd = \"no/such/folder\"", "not a folder"),
        ] {
            let e = format!("{:#}", text(bad).expect_err(bad));
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn lookup_order() {
        let root = std::env::temp_dir().join(format!("tui-workspace-cfg-{}", std::process::id()));
        let (proj, user) = (root.join("proj"), root.join("user"));
        std::fs::create_dir_all(proj.join("sub")).unwrap();
        std::fs::create_dir_all(user.join("layouts")).unwrap();
        let name = |arg| Config::load(&proj, Some(&user), arg).map(|c| c.layout.name.unwrap());

        let e = format!("{:#}", name(None).unwrap_err());
        assert!(e.contains(PROJECT_FILE) && e.contains("config.toml") && e.contains("Sample"), "{e}");
        std::fs::write(user.join("config.toml"), "layout = \"work\"\nshell = \"sh\"\nscrollback = 5").unwrap();
        assert!(format!("{:#}", name(None).unwrap_err()).contains("work.toml"));
        std::fs::write(user.join("layouts/work.toml"), "[layout]\nname = \"user\"").unwrap();
        assert_eq!(name(None).unwrap(), "user");
        std::fs::write(proj.join(PROJECT_FILE), "[layout]\nname = \"project\"\ncwd = \"sub\"").unwrap();
        assert_eq!(name(None).unwrap(), "project", "the project file wins");
        assert_eq!(name(Some("work")).unwrap(), "user", "the command line wins");
        let c = Config::load(&proj, Some(&user), None).unwrap();
        assert_eq!((c.scrollback, c.spec(&c.layout).unwrap().cwd), (5, proj.join("sub")));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
