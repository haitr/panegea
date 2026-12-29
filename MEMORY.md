# Memory

## User preferences
- Commit only when asked. Ask instead of guessing on design choices.
- TUI only, single exe; no GUI, no dylibs. Why: "the target is only TUI app".

## Decisions (user's choices, 2026-12-28)
- Mod key = a tap of Ctrl+Shift, not held; then a plain key. Why: plain digits belong to programs (Claude menus, shells), Ctrl+Space is taken, a lone Alt was not wanted.
- Mod mode ends after one command, resize and animation cycling (`a`, not saved) excepted; `sticky` changes that.
- Mod mode shows a border animation (all kinds in `anim.rs`, picked in TOML) and lights up the permanent status bar.
- The shell must be set in the TOML; no built-in default. No TOML = `panegea` asks: create one through init, or run the default (2 columns) unsaved with a preview (user's choice, 2026-12-29); without a terminal, an error with a sample.
- Shell exit 0 closes the panel, another code keeps it. Bordered boxes. Hover focuses. Live splits are not saved.

- The terminal's own clear (Windows Terminal ClearBuffer) clears only the focused panel: `platform/windows.rs` polls whether our left border vanished from the console buffer, then the rest is redrawn. Why: terminals send no event for it, and the user wanted the clear caught, not the key (a keyboard hook was built and dropped).
- OS code lives in `platform/`, terminal-specific code in `hosts/`, one file each. Why: the user will test and extend Ghostty and kitty (macOS, Linux) later and wants one place per system. Ghostty 1.4 on Linux: the user went through the checklist (now `CHECKLIST.md`) by hand, all fine (2026-12-29); kitty and macOS are untried.
- Ghostty ignores its own `clear_screen` while a full-screen program runs (read in its source, 2026-12), so clearing there is Mod then `k`.
- The project, crate, command and config folder are all `panegea` (Pangaea, all panes as one land); the repo was `tui-workspace` with the command `workspace` before. Why: the user found the old name cheesy (2026-12-29) and chose this over `panefile`; `paneful` is already a terminal multiplexer.
- The project file is `.panegea.toml`, renamed through `file` in the user config.toml only; the older names `.workspace.toml` and `.tui-workspace.toml` are not read. Why: the user's choice (2026-12-29); a layout file cannot name itself.
- Layouts are written `layout = { split = ..., children = [...] }` in the README, the docs, the sample and what `panegea init` writes, not as a `[layout]` section (still read, as TOML makes them the same). Why: the user's choice (2026-12-29); `columns`/`rows` instead of `split` was offered and refused.
- `size = "*"` takes the rest, quoted because TOML has no bare `*`. Why: the user does not want to make sizes add up to 100.
- `panegea init`: inline picker that looks like Claude Code's question with preview (limited width, padded preview box; the user asked for exactly that; only panel names in it, no sizes, and templates carry no `cmd`), saves and launches, asks before overwriting, writes a detected shell only if the user config sets none (user's choices, 2026-12-29). Why the shell is written: there is still no built-in default, so it must be visible in the file.
- `Cargo.lock` stays ignored by git. Why: the user's choice (2026-12-29), knowing that a fresh clone then builds with untested newer versions.
- Releases are manual: bump `version` in the root `Cargo.toml`, push, `gh workflow run release`. Why: the user chose claude-code-session-manager's flow over building on every push (2026-12-29); no `--locked`, as `Cargo.lock` is not in git.
- Mod hints that do not fit take a second row over the panels' last line, never more. Why: no program is resized, all hints stay visible (user's choice, 2026-12-29), and `watch_wiped` on Windows needs the left borders.

## Gotchas
- crossterm on Windows never reports lone modifiers, so `platform/windows.rs` polls `GetAsyncKeyState` while the window has focus. Why: checked on the user's machine, 12 of 12 taps caught, Ctrl+Shift+F and unfocused taps ignored.
- Git Bash often loses the first key typed after a pty resize; PowerShell never did (0 of 32). Why: when bash does not repaint its prompt after the resize, the next key is eaten. Measured in a bare pty, losses out of 16: built-in conhost 1 to 9, conpty.dll 1.25 0 on grow but 4 to 10 on shrink. Tried without a reliable fix: waiting, win32-input-mode keys, focus events, a second resize, a Shift or key-up event. Tests send an extra Enter first.
- Windows Terminal pastes reach crossterm as single key events, never as `Event::Paste`.
