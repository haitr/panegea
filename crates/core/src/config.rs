//! TOML config: embedded defaults, then the user's config.toml, then the layout file; validated before the UI starts.
use crate::action::{Keymap, ModKey};
use crate::layout::{Node, OneOrMany};
use crate::theme::Styles;
use anyhow::{Context, Result, bail};
use ratatui::style::Style;
use ratatui_themes::ThemeName;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const DEFAULT: &str = include_str!("../../../config/default.toml");

const SAMPLE: &str = r#"shell = ["C:/Program Files/Git/bin/bash.exe", "--login", "-i"]   # or "pwsh", "/bin/zsh", ...

layout = {
  split = "horizontal", children = [
    { size = 40, split = "vertical", children = [
      { size = 50, name = "run", cmd = "echo hello" },
      { size = "*", name = "shell" },
    ] },
    { size = "*", name = "claude", cmd = "claude" },
  ]
}"#;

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

/// `$XDG_CONFIG_HOME/panegea`, falling back to `~/.config/panegea`.
pub fn user_dir() -> Option<PathBuf> {
    let var = |k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME").or_else(|| var("USERPROFILE"))?.join(".config")))?;
    Some(base.join("panegea"))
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

/// Where the layout comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// The project file in the current folder, else the layout named in the user's config.toml.
    Project,
    /// A file in the user's layouts/, without `.toml`.
    Named(String),
    /// Any file; a relative path starts at the current folder.
    File(PathBuf),
    /// A layout file's text that is on no disk; relative `cwd`s start at the current folder.
    Text(String),
}

/// The built-in defaults with the user's config.toml on top.
struct Base {
    table: toml::Table,
    /// Name of the project file.
    file: String,
    /// `layout` in config.toml: a name in layouts/.
    layout: Option<String>,
}

impl Base {
    fn read(user: Option<&Path>) -> Result<Self> {
        let mut table: toml::Table = DEFAULT.parse().context("built-in default config")?;
        let mut layout = None;
        if let Some(p) = user.map(|d| d.join("config.toml")).filter(|p| p.is_file()) {
            let mut t = read(&p)?;
            match t.remove("layout") {
                None => {}
                Some(toml::Value::String(s)) => layout = Some(s),
                Some(_) => bail!("{}: `layout` is the name of a file in layouts/, not a table", p.display()),
            }
            merge(&mut table, t);
        }
        // Taken out, so that a layout file cannot set it: by then it has been used.
        let file = match table.remove("file") {
            Some(toml::Value::String(s)) if Path::new(&s).file_name() == Some(s.as_ref()) => s,
            v => bail!("config.toml: `file` must be a file name without a folder, not {}", v.map_or(String::new(), |v| v.to_string())),
        };
        Ok(Self { table, file, layout })
    }
}

/// What `panegea init` needs to know before there is a layout.
pub struct Project {
    pub file: PathBuf,
    /// Neither the file nor a layout named in config.toml is there to open.
    pub missing: bool,
    /// The user's config.toml sets a shell, so the file needs none.
    pub has_shell: bool,
    pub styles: Styles,
}

impl Project {
    pub fn find(start: &Path, user: Option<&Path>) -> Result<Self> {
        let Base { mut table, file, layout } = Base::read(user)?;
        let file = start.join(file);
        let mut take = |k| table.remove(k).with_context(|| format!("no `{k}`"));
        let theme: ThemeName = take("theme")?.try_into().context("theme")?;
        let overrides: HashMap<String, Style> = take("theme_overrides")?.try_into().context("theme_overrides")?;
        Ok(Self {
            missing: layout.is_none() && !file.is_file(),
            file,
            has_shell: table.contains_key("shell"),
            styles: Styles::new(theme, &overrides),
        })
    }
}

impl Config {
    /// The user's config.toml applies whatever the source.
    pub fn load(start: &Path, user: Option<&Path>, source: Source) -> Result<Self> {
        let Base { mut table, file: project, layout } = Base::read(user)?;
        let in_layouts = |n: &str| {
            let dir = user.context("no home folder to look for layouts in")?;
            anyhow::Ok(dir.join("layouts").join(format!("{n}.toml")))
        };
        let project_file = start.join(&project);
        let (file, hint) = match source {
            Source::File(p) => {
                let p = start.join(p);
                if !p.is_file() {
                    bail!("no such layout file: {}", p.display());
                }
                (p, false)
            }
            Source::Text(text) => {
                merge(&mut table, text.parse()?);
                return Self::from_table(table, start, start);
            }
            Source::Named(n) => (in_layouts(&n)?, false),
            Source::Project => match layout {
                Some(n) if !project_file.is_file() => (in_layouts(&n)?, false),
                _ => (project_file, true),
            },
        };
        if !file.is_file() {
            let mut msg = format!("no layout found. Checked:\n  {}\n", file.display());
            if hint && let Some(u) = user {
                msg += &format!("  `layout = \"<name>\"` in {}\n", u.join("config.toml").display());
            }
            bail!("{msg}\n`panegea init` writes a {project} for you. Sample:\n\n{SAMPLE}\n");
        }
        merge(&mut table, read(&file)?);
        Self::from_table(table, file.parent().unwrap_or(start), start).with_context(|| file.display().to_string())
    }

    fn from_table(table: toml::Table, base: &Path, start: &Path) -> Result<Self> {
        if !matches!(table.get("layout"), Some(toml::Value::Table(_))) {
            bail!("needs a layout: `layout = {{ ... }}`");
        }
        let raw: Raw = table.try_into()?;
        raw.layout.validate().context("layout")?;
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
        let mut table = Base::read(None)?.table;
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
            ("shell = \"a\"", "needs a layout"),
            ("shell = \"a\"\ntypo = 1\n[layout]", "typo"),
            ("shell = \"a\"\nfile = \"b.toml\"\n[layout]", "file"),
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
        let root = std::env::temp_dir().join(format!("panegea-cfg-{}", std::process::id()));
        let (proj, user) = (root.join("proj"), root.join("user"));
        std::fs::create_dir_all(proj.join("sub")).unwrap();
        std::fs::create_dir_all(user.join("layouts")).unwrap();
        let load = |source| Config::load(&proj, Some(&user), source);
        let name = |arg: Option<&str>| {
            load(arg.map_or(Source::Project, |n| Source::Named(n.into()))).map(|c| c.layout.name.unwrap())
        };
        let project = || Project::find(&proj, Some(&user)).unwrap();
        assert_eq!((project().file, project().has_shell, project().missing), (proj.join(".panegea.toml"), false, true));

        let e = format!("{:#}", name(None).unwrap_err());
        assert!(e.contains(".panegea.toml") && e.contains("panegea init") && e.contains("config.toml") && e.contains("Sample"), "{e}");
        std::fs::write(user.join("config.toml"), "layout = \"work\"\nshell = \"sh\"\nscrollback = 5").unwrap();
        assert!(format!("{:#}", name(None).unwrap_err()).contains("work.toml"));
        assert!(!project().missing, "a layout is named, so its absence is an error");
        assert_eq!(load(Source::Text("[layout]\nname = \"text\"".into())).unwrap().scrollback, 5, "config.toml applies");
        std::fs::write(user.join("layouts/work.toml"), "[layout]\nname = \"user\"").unwrap();
        assert_eq!(name(None).unwrap(), "user");
        std::fs::write(proj.join(".panegea.toml"), "[layout]\nname = \"project\"\ncwd = \"sub\"").unwrap();
        assert_eq!(name(None).unwrap(), "project", "the project file wins");
        assert_eq!(name(Some("work")).unwrap(), "user", "the command line wins");
        let c = load(Source::Project).unwrap();
        assert_eq!((c.scrollback, c.spec(&c.layout).unwrap().cwd), (5, proj.join("sub")));
        // any file: relative to the current folder, its `cwd`s relative to its own
        std::fs::create_dir_all(proj.join("sub/deep")).unwrap();
        std::fs::write(proj.join("sub/x.toml"), "[layout]\nname = \"file\"\ncwd = \"deep\"").unwrap();
        for p in [PathBuf::from("sub/x.toml"), proj.join("sub/x.toml")] {
            let c = load(Source::File(p)).unwrap();
            assert_eq!((c.layout.name.as_deref(), c.scrollback), (Some("file"), 5));
            assert_eq!(c.spec(&c.layout).unwrap().cwd, proj.join("sub").join("deep"));
        }
        assert!(format!("{:#}", load(Source::File("no.toml".into())).unwrap_err()).contains("no such layout file"));
        // another project file name
        assert!(project().has_shell);
        std::fs::write(user.join("config.toml"), "file = \"my.toml\"\nlayout = \"work\"\nshell = \"sh\"").unwrap();
        assert_eq!((name(None).unwrap(), project().file), ("user".into(), proj.join("my.toml")));
        std::fs::write(proj.join("my.toml"), "[layout]\nname = \"mine\"").unwrap();
        assert_eq!(name(None).unwrap(), "mine");
        std::fs::write(user.join("config.toml"), "file = \"a/b.toml\"").unwrap();
        assert!(name(None).unwrap_err().to_string().contains("file name"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
