# tui-workspace

Opens a set of terminal panels described in a TOML file, all inside one terminal window, and starts each panel's command.

## Run

```
./ops.sh run              # debug build, run in the current folder
./ops.sh install          # release build into ~/.cargo/bin
workspace                 # ./.tui-workspace.toml, else the layout named in the user config
workspace work            # ~/.config/tui-workspace/layouts/work.toml
cargo test --workspace
```

Starting it runs the commands in the project file, so read a `.tui-workspace.toml` you did not write first.

## Layout file

```toml
shell = ["C:/Program Files/Git/bin/bash.exe", "--login", "-i"]   # required; a panel may set its own

[layout]
split = "horizontal"            # side by side; "vertical" = stacked
children = [
  { size = 42, split = "vertical", children = [
    { size = 55, name = "trigger", cmd = "cargo make trigger" },
    { size = 45, name = "shell" },
  ] },
  { size = 58, name = "claude", cmd = "claude" },
]
```

- Sizes are percentages and must add up to 100 among siblings.
- A panel takes `name`, `cmd`, `cwd` (relative to the file) and `shell`, all optional.
- `cmd` is typed into the shell, so when it ends you are back at the prompt.
- Tabs: `split = "tabs"` at the root, each child with a `title`.
- Every setting in `config/default.toml` can be overridden here or in `~/.config/tui-workspace/config.toml`.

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
- A panel closes when its shell ends, unless the exit code is not 0; then it stays, showing the code.

## Trying another terminal

Only Windows Terminal is in daily use. The tests pass on Linux, macOS only compiles, and Ghostty and kitty were never tried. There, check:

1. Tap Ctrl+Shift: the border animates. Not after Ctrl+Shift+F.
2. Typing Korean (or another input method), then Enter. If it breaks, set `key = "f12"` under `[mod]`: that leaves the keyboard protocol off.
3. Pasting several lines into Claude Code does not submit them.
4. Hover focuses, the wheel scrolls, a drag selects and copies.
5. Mod then `k` clears only the focused panel.
6. After quitting, the shell takes keys normally.

Fixes go to `crates/tui/src/platform/unix.rs`, or to the terminal's file in `crates/tui/src/hosts/` when only that one differs.
