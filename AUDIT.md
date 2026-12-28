# Audit

Whole-repo audit of the first commit (`a805b06`; audited just before its `--locked` removal in `ops.sh`), 2026-12-28, by a separate read-only agent. Nothing below is fixed yet. When an item is
fixed, delete it here.

**Verdict:** healthy on Windows. Fix 1 and 2 before the first use on Linux or macOS, then 3 and 4.

"Reproduced" means shown in a scratch copy with synthetic input, not in a real terminal, unless noted.

## Before using it on Linux or macOS

1. **The terminal's own Ctrl+Shift shortcuts count as a Mod tap** (`crates/tui/src/platform/unix.rs`, `read_input`, `KeyTaps`)
   - Problem: the terminal keeps the V of Ctrl+Shift+V, so the app sees Ctrl and Shift go down and up: a clean tap. After a paste the app is in Mod mode, and the next letter is a command; `x` closes the panel. Also, a shortcut that takes focus away loses the releases, and the next real tap is ignored once.
   - Fix: start the tap over on `Event::Paste`, `Event::FocusLost` and a mouse button press. Ctrl+Shift+C sends no event, so it cannot be caught; `key = "f12"` is the way out.
   - Status: focus case reproduced; paste case only read in the code.
2. **Pressing Shift or Ctrl closes a popup** (`crates/core/src/app.rs`, `App::key`)
   - Problem: with the kitty keyboard protocol a modifier alone arrives as a key press. Typing a capital `Y` on the quit popup closes the popup and sends `Y` to the program. The press also drops the selection highlight.
   - Fix: return early for `KeyCode::Modifier(_)`.
   - Status: reproduced.

## Should fix

3. **A paste in Mod mode runs its first letter as a command** (`crates/tui/src/main.rs`, `Ui::paste`)
   - Problem: with Mod mode on, pasting text that starts with `x` closes the focused panel. On the quit popup, text that starts with `y` quits the app.
   - Fix: delete the `else if` branch, so such a paste is ignored.
   - Status: reproduced.
4. **`./ops.sh install` fails while `workspace` is running** (`ops.sh`, `install`)
   - Problem: Windows does not let a running exe be overwritten.
   - Fix: rename the old exe to `.old` before copying; Windows allows that.
   - Status: reproduced with a stand-in exe.
5. **Help and the Mod key hints are cut in a small window** (`crates/tui/src/draw.rs`, `crates/tui/src/statusbar.rs`)
   - Problem: at 80x24 with three panels the hints lose "q quit" and "esc leave", and the help loses its mouse rows.
   - Fix: build the help from `statusbar::hints`, which already groups keys.
   - Status: reproduced.
6. **No test for how a paste is put together on Windows** (`crates/tui/src/platform/windows.rs`, `read_input`)
   - Problem: only `is_paste` is tested. If the loop around it breaks, pasted lines submit one by one in Claude Code.
   - Fix: move the burst-to-events part into a function and test it with press and release pairs.
   - Status: read in the code. It works today.

## Nice to have

7. **A selection slides off its text once the history is full** (`crates/core/src/select.rs`, `App::event`). At 10,000 stored lines each new line shifts the row numbers, so a drag copies other lines than the marked ones. Fix: drop the selection when its panel gets output while the history is full. Reproduced at the vt100 level.
8. **The right-hand hint covers the end of a long panel title** (`crates/tui/src/statusbar.rs`). Fix: use the real width of the left line instead of `x + 30`. Reproduced.
9. **Clear types Ctrl+L into a program that is reading a line** (`crates/core/src/pane.rs`, `clear`). A password prompt then gets a wrong password. No clean fix; add it to the known limits in the README. Read in the code.
10. **Four lines hold a single space**, and the line after each is indented one space too far (`crates/core/src/action.rs:42`, `crates/core/src/layout.rs:5`, `:226`, `:408`).
11. **`unicode-width` is a direct dependency for one check** (`crates/tui/src/draw.rs`). `text.contains('\u{FE0F}')` does the same.
12. **Any `+` inside an argument starts chain mode** (`ops.sh`). Fix: chain only when an argument is exactly `+`.

## Open decision

- `Cargo.lock` is ignored by git, so a fresh clone builds with the newest matching dependencies, which were never tested with this code. Commit it, or keep it ignored.

## Checked and fine

- Clippy is clean and all 31 tests pass, also when repeated.
- About 80,000 random steps (keys, mouse, pastes, exits, window sizes down to 1x1): no panic, state stays consistent.
- The real exe in a headless pseudo console: starts, draws, quits in about 50 ms, leaves no child process, also after a hard kill.
- One panel flooded with output: other panels, resize and quit answer within 10 to 40 ms.
- Idle: 47 ms of CPU in 20 s, 10 MB of memory. Full history: 7 to 33 MB per panel.
- Program output cannot reach the real terminal as escape codes.
- Config errors, `--help` and wrong arguments.

## Not checked

- Real Linux or macOS terminals: kitty, Ghostty, input methods, the keyboard protocol.
- The Ctrl+Shift tap and "Clear buffer" on Windows with real keys (the user has tried both by hand).
- Shells other than Git Bash, very large pastes, the mouse inside programs that take it.
