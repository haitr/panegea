# 🪟 panegea

**Your whole dev setup in one terminal window, from one TOML file.**

![Typing panegea opens every panel; Ctrl+Shift and a key jumps to one or maximizes it](docs/demo.svg)

```toml
# .panegea.toml
shell = ["C:/Program Files/Git/bin/bash.exe", "--login", "-i"]

layout = {
  split = "horizontal", children = [
    { size = 40, split = "vertical", children = [
      { name = "server", cmd = "npm run dev" },
      { name = "shell" },
    ] },
    { name = "claude", cmd = "claude" },
  ]
}
```

Type `panegea`. Every panel opens and starts its command.

Need more room? Use tabs:

```toml
layout = {
  split = "tabs", children = [
    { title = "dev", split = "horizontal", children = [
      { name = "server", cmd = "npm run dev" },
      { name = "claude", cmd = "claude" },
    ] },
    { title = "logs", cmd = "tail -f app.log" },
  ]
}
```

## 🚀 Get started

Needs Rust and Bash (Git Bash on Windows).

```sh
git clone https://github.com/haitr/panegea
cd panegea && ./ops.sh install

cd ~/my-project
panegea init    # pick a layout, save it, open it
```

## ✨ Features

- 🐚 **Real shells:** when a command ends, you are back at its prompt
- 🧩 **Live layout:** split, resize, maximize and close panels as you work
- 🖱️ **Mouse:** hover to focus, drag to copy, drag a border to resize
- 🎨 **Tabs, themes and animated borders**, all set in TOML

## ⌨️ Keys

Tap **Ctrl+Shift**, then one key:

`1`-`9` focus · `z` maximize · `\` `-` split · arrows resize · `[` `]` tabs · `x` close · `?` help · `q` quit

## 💡 Good to know

- 💻 Used on Windows Terminal and on Ghostty (Linux). macOS compiles but is untested.
- ⚠️ Opening a layout runs its commands, so read a `.panegea.toml` you did not write.

📖 [Full reference](docs/reference.md) · ⚙️ [All settings](config/default.toml)

## 📄 License

[MIT](LICENSE)
