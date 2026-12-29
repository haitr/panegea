# Reference

Opens a set of terminal panels described in a TOML file, all inside one terminal window, and starts each panel's command.

## Run

```
./ops.sh run              # debug build, run in the current folder
./ops.sh install          # release build into ~/.cargo/bin
panegea init              # choose a layout, save it as ./.panegea.toml and open it
panegea                   # ./.panegea.toml, else the layout named in the user config, else asks
panegea work              # ~/.config/panegea/layouts/work.toml
panegea -f some/x.toml    # any layout file
cargo test --workspace
```

Starting it runs the commands in the project file, so read a `.panegea.toml` you did not write first.

## Layout file

```toml
shell = ["C:/Program Files/Git/bin/bash.exe", "--login", "-i"]   # required; a panel may set its own

layout = {
  split = "horizontal", children = [   # side by side; "vertical" = stacked
    { size = 42, split = "vertical", children = [
      { size = 55, name = "trigger", cmd = "cargo make trigger" },
      { size = "*", name = "shell" },
    ] },
    { size = "*", name = "claude", cmd = "claude" },
  ]
}
```

- `size` is a percentage of the parent, or `"*"` (also when left out) for the rest; several `"*"` share it equally. Without a `"*"`, siblings must add up to 100.
- A panel takes `name`, `cmd`, `cwd` (relative to the file) and `shell`, all optional.
- `cmd` is typed into the shell, so when it ends you are back at the prompt.
- Settings with their own section, such as `[mod]`, go below `layout`. The section form `[layout]` with `split` and `children` under it means the same.
- Tabs: `split = "tabs"` at the root, each child with a `title`.
- Every setting in `config/default.toml` can be overridden here or in `~/.config/panegea/config.toml`.
- `file = "name.toml"` in that config.toml, and only there, changes the name `.panegea.toml`.
- `panegea init` writes the shell it finds (Git Bash, else PowerShell; `$SHELL` outside Windows) unless config.toml sets one.
- Without any layout, `panegea` asks: create a file (`init`), or run the default, two columns, without saving it.

## Keys

Tap **Ctrl+Shift** (press and release, no other key) to enter Mod mode. The focused panel's border animates and the bottom
row lists the keys. Then press one:

| Key | Action |
|---|---|
| `1`-`9` | focus that panel |
| `z` | maximize / restore |
| `\` `-` | split right / down |
| arrows | resize (stays in Mod mode) |
| `x` | close the panel and its programs |
| `k` | clear the focused panel: screen and history |
| `a` | next animation (stays in Mod mode, not saved) |
| `[` `]` | previous / next tab |
| `?` `q` | help / quit |

The terminal's own clear shortcut (Windows Terminal: "Clear buffer") clears only the focused panel, screen and history; the others are drawn again. Windows only.

Esc or another tap leaves. Everything else typed outside Mod mode goes to the program.

`[mod]` sets the key, `sticky = true` (stay in Mod mode) and `animation`: `pulse`, `running`, `rainbow`, `dim`, `none`.

Mouse: hover focuses, wheel scrolls, drag selects and copies, dragging a border resizes. Programs that use the mouse get it instead.

## Known limits

- Git Bash often drops the first key typed after its panel was resized (split, close, maximize, border drag, window resize). It also happens without this app, in a plain pseudo console; PowerShell is not affected.
- Outside Windows, tapping modifiers needs a terminal with the kitty keyboard protocol. Otherwise set `key = "f12"` or similar.
- Clearing a panel sends Ctrl+L to its program. One that is reading a line, such as a password prompt, takes it as input: delete it before typing on.
- Outside Windows, a terminal shortcut such as Ctrl+Shift+C counts as a tap of Ctrl+Shift, as the terminal does not report the C. A drag already copies; `key = "f12"` avoids it.
- A panel closes when its shell ends, unless the exit code is not 0; then it stays, showing the code.

## Trying another terminal

Go through [CHECKLIST.md](../CHECKLIST.md); it also lists the terminals tried so far. macOS only compiles.

Fixes go to `crates/tui/src/platform/unix.rs`, or to the terminal's file in `crates/tui/src/hosts/` when only that one differs.
