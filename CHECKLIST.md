# New terminal checklist

Start with `./ops.sh run` in a folder that has a `.tui-workspace.toml`.

**Mod mode**
- [ ] Ctrl+Shift tap starts it
- [ ] Esc or a second tap leaves
- [ ] Ctrl+Shift+F does not start it
- [ ] First tap works after switching windows
- [ ] Narrow window: hints wrap to a second row

**Typing and pasting**
- [ ] Korean, then Enter
- [ ] Paste shortcut pastes, Mod mode stays off
- [ ] Multi-line paste into Claude Code does not submit

**Mouse**
- [ ] Hover focuses
- [ ] Wheel scrolls
- [ ] Drag copies to the clipboard
- [ ] Border drag resizes

**Clear and quit**
- [ ] Mod, `k` clears only the focused panel
- [ ] Terminal's own clear leaves no blank panels
- [ ] Mod, `q`, capital `Y` quits
- [ ] Shell takes keys normally afterwards

If taps or Korean fail, set `key = "f12"` under `[mod]`.

| Terminal | System | Result |
|---|---|---|
| Windows Terminal | Windows | daily use |
| Ghostty 1.4 | Linux | works, 2026-12-29 (own clear not tried) |
| kitty | | not tried |
