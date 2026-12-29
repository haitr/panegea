# tui-workspace

**Your whole dev setup in one terminal window, from one TOML file.**

```
╭ server ──────────────╮╭ claude ──────────────────────────╮
│ $ npm run dev        ││ $ claude                         │
│ ready on :3000       ││ > fix the login bug              │
│                      ││                                  │
╰──────────────────────╯│                                  │
╭ shell ───────────────╮│                                  │
│ $ git status         ││                                  │
│                      ││                                  │
╰──────────────────────╯╰──────────────────────────────────╯
```

```toml
# .workspace.toml
shell = ["C:/Program Files/Git/bin/bash.exe", "--login", "-i"]

[layout]
split = "horizontal"
children = [
  { size = 40, split = "vertical", children = [
    { name = "server", cmd = "npm run dev" },
    { name = "shell" },
  ] },
  { name = "claude", cmd = "claude" },
]
```

Type `workspace`. Every panel opens and starts its command.

## Get started

Needs Rust and Bash (Git Bash on Windows).

```sh
git clone https://github.com/haitr/tui-workspace
cd tui-workspace && ./ops.sh install

cd ~/my-project
workspace init    # pick a layout, save it, open it
```

## Features

- **Real shells:** when a command ends, you are back at its prompt
- **Live layout:** split, resize, maximize and close panels as you work
- **Mouse:** hover to focus, drag to copy, drag a border to resize
- **Tabs, themes and animated borders**, all set in TOML

## Keys

Tap **Ctrl+Shift**, then one key:

`1`-`9` focus · `z` maximize · `\` `-` split · arrows resize · `x` close · `?` help · `q` quit

## Good to know

- Used on Windows Terminal and on Ghostty (Linux). macOS compiles but is untested.
- Opening a workspace runs its commands, so read a `.workspace.toml` you did not write.

[Full reference](docs/reference.md) · [All settings](config/default.toml)
