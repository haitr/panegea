# tui-workspace

Terminal panels from a TOML file, drawn by ratatui, one shell per panel. Structure follows `../git-dang` (core without drawing,
frontend apart), but as a single exe. Usage and keys: `docs/reference.md`; `README.md` is only the short pitch. Every setting: `config/default.toml`.

## Memory
Project memory lives in this repo's `MEMORY.md`, not in `~/.claude/projects/*/memory`. Read it at session start; add or update one
entry per lasting fact (rule, then `Why:`), and delete stale ones.

## Run and test

```
./ops.sh build|run [debug|release]      # run: in the current folder
./ops.sh pack | install
cargo test --workspace                  # tests start real shells (Git Bash on Windows, bash elsewhere)
cargo clippy --workspace --all-targets  # keep clean; add --target x86_64-unknown-linux-gnu or aarch64-apple-darwin for the others
```

## Architecture

```
config/default.toml   embedded defaults
crates/core/          lib: no drawing, no terminal IO
  config.rs    defaults < user config.toml < layout file; lookup order; validation; PaneSpec
  layout.rs    Node (as written) -> Tree (live): rects, dividers, split, close, resize
  action.rs    commands, key strings, Keymap, ModKey (tap of modifiers, or a key)
  app.rs       App: tabs, focus, Mod mode, popups, mouse routing
  pane.rs      Pane: pty + threads + vt100 screen; answers terminal queries
  encode.rs    keys, pastes, mouse -> bytes for programs
  select.rs    drag selection, base64
  theme.rs     palette -> Styles
  template.rs  layouts offered by `workspace init`
crates/tui/           bin
  main.rs      command line, terminal setup, input thread (paste bursts), event loop
  init.rs      inline picker of `workspace init` and of `workspace` without a layout; reads keys itself, before the input thread exists
  draw.rs      boxes, terminal cells, scrollbar, popups
  anim.rs      all Mod mode animations
  statusbar.rs bottom row: tabs, or key hints in Mod mode
  tap.rs       what counts as a tap of modifiers
  platform/    all code that depends on the OS; both files provide setup, restore, watch, read_input, detect_shell
    windows.rs   polls the keyboard for the tap, notices a wiped window (clears the focused panel), builds pastes from key bursts
    unix.rs      macOS + Linux: taps through the kitty keyboard protocol
  hosts/       what depends on the terminal program: trait Host, detection by environment variables
    windows_terminal.rs, ghostty.rs, kitty.rs, other.rs (defaults)
  tests.rs     end to end: real shells, TestBackend
```

- **One bounded channel** carries input, Mod taps and panel events; the loop sleeps on it and draws after each batch (12 ms). Only a moving animation adds a clock.
- **Per panel three threads:** reader, writer (a program that does not read never blocks the app), and one waiting for the shell's exit, since a ConPTY reader gets no end of file.
- **ConPTY asks for the cursor position at start;** `pane::Extra` replies. It also collects titles, OSC 52 copies and synchronized updates.
- **Closing a pty happens on its own thread** (`Pane::kill`); output must still be read meanwhile, so `run` drains the channel during shutdown.
- **Panel sizes are fractions of 100** cut without gaps (`layout::cut`); every tab's panels are kept at their real size (`App::fit`).
- **The status bar row is always there,** so Mod mode never resizes programs; hints that need a second row cover the panels' last line.
- **Paste on Windows** arrives as single key events; `platform::windows::read_input` turns a burst into one paste (`is_paste`), keeping an IME syllable + Enter as typing.
- **`#[cfg]` for an OS belongs in `platform/` only** (exception: the shell path in `tests.rs`). New terminal: copy a file in `hosts/`, implement `detect`, add it to `ALL`.
- **Not tui-term:** it pins an older vt100, and selection needs our own cell drawing.
