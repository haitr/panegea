//! The layouts `panegea init` offers. What is previewed is the very text that gets written.
use crate::layout::Node;
use anyhow::{Context, Result};

pub struct Template {
    pub title: &'static str,
    layout: &'static str,
}

pub const ALL: [Template; 4] = [
    Template {
        title: "2 columns",
        layout: r#"layout = {
  split = "horizontal", children = [
    { size = 30, name = "left" },
    { size = "*", name = "right" },
  ]
}
"#,
    },
    Template {
        title: "2 rows",
        layout: r#"layout = {
  split = "vertical", children = [
    { size = 30, name = "top" },
    { size = "*", name = "bottom" },
  ]
}
"#,
    },
    Template {
        title: "3 panels",
        layout: r#"layout = {
  split = "horizontal", children = [
    { size = 20, split = "vertical", children = [
      { size = 50, name = "top" },
      { size = "*", name = "bottom" },
    ] },
    { size = "*", name = "right" },
  ]
}
"#,
    },
    Template {
        title: "2 tabs",
        layout: r#"layout = {
  split = "tabs", children = [
    { title = "one", split = "horizontal", children = [
      { size = 30, name = "left" },
      { size = "*", name = "right" },
    ] },
    { title = "two", name = "full" },
  ]
}
"#,
    },
];

/// What `panegea` runs when there is no layout file and the user does not want one.
pub const DEFAULT: &Template = &ALL[0];

impl Template {
    pub fn node(&self) -> Result<Node> {
        let mut table: toml::Table = self.layout.parse()?;
        let node: Node = table.remove("layout").context("no layout")?.try_into()?;
        node.validate()?;
        Ok(node)
    }

    /// The whole layout file; `shell`: program and arguments, `None` when the user's config.toml sets it.
    pub fn file(&self, shell: Option<Vec<String>>) -> String {
        let shell = shell.map(|s| format!("shell = {}\n\n", toml::Value::from(s))).unwrap_or_default();
        shell + self.layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn templates_are_valid_files() {
        let shell = vec![r"C:\new\it's.exe".to_string(), "a \"b\"".to_string()];
        for t in &ALL {
            let c = Config::from_text(&t.file(Some(shell.clone())), &std::env::temp_dir()).expect(t.title);
            assert_eq!(c.spec(c.layout.panels()[0]).unwrap().shell, shell);
            assert_eq!(c.layout.panels().len(), t.node().unwrap().panels().len());
            assert!(c.layout.panels().iter().all(|p| p.cmd.is_none()), "commands are the user's to add");
            assert!(t.file(None).starts_with("layout = {"));
        }
    }
}
