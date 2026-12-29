//! End to end without a terminal: real shells in real ptys, synthetic input, ratatui's TestBackend.
use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, ModifierKeyCode, MouseEvent};
use std::sync::mpsc::channel;
use tui_workspace_core::app::Popup;
use tui_workspace_core::layout::PaneId;

const SIZE: (u16, u16) = (100, 30);

struct T {
    ui: Ui,
    rx: Receiver<Msg>,
    term: Terminal<TestBackend>,
}

fn shell() -> &'static str {
    // --norc / --noprofile: the tester's prompt must not matter
    if cfg!(windows) { r#"shell = ["C:/Program Files/Git/bin/bash.exe", "--noprofile", "--norc"]"# } else { r#"shell = ["bash", "--noprofile", "--norc"]"# }
}

impl T {
    fn new(layout: &str) -> T {
        T::sized(layout, SIZE)
    }

    fn sized(layout: &str, (w, h): (u16, u16)) -> T {
        let cfg = Config::from_text(&format!("{}\n{layout}", shell()), &std::env::temp_dir()).unwrap();
        let term = Terminal::new(TestBackend::new(w, h)).unwrap();
        let (tx, rx) = channel();
        let area = draw::areas(ratatui::layout::Rect::new(0, 0, w, h)).0;
        let app = App::new(cfg, area, Arc::new(move |e| drop(tx.send(Msg::Pane(e)))));
        T { ui: Ui::new(app), rx, term }
    }

    fn screen(&mut self) -> String {
        self.term.draw(|f| self.ui.draw(f)).unwrap();
        let b = self.term.backend().buffer();
        (0..b.area.height).map(|y| (0..b.area.width).map(|x| b[(x, y)].symbol()).collect::<String>() + "\n").collect()
    }

    /// Handle panel events until `ok`; fails with the screen after 15 s.
    fn until(&mut self, what: &str, ok: impl Fn(&mut T) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !ok(self) {
            assert!(Instant::now() < end, "timed out: {what}\n{}", self.screen());
            if let Ok(m) = self.rx.recv_timeout(Duration::from_millis(50)) {
                self.ui.handle(m);
            }
        }
    }

    fn see(&mut self, text: &str) {
        self.until(text, |t| t.screen().contains(text));
    }

    fn press(&mut self, code: KeyCode) {
        self.ui.handle(Msg::Input(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
    }

    fn typing(&mut self, s: &str) {
        s.chars().for_each(|c| self.press(if c == '\n' { KeyCode::Enter } else { KeyCode::Char(c) }));
    }

    /// Mod, then a command key.
    fn cmd(&mut self, c: char) {
        self.ui.handle(Msg::ModTap);
        self.press(KeyCode::Char(c));
    }

    fn mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) {
        self.ui.handle(Msg::Input(Event::Mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE })));
    }

    fn sizes(&self) -> Vec<(PaneId, u16, u16)> {
        self.ui.app.rects().into_iter().map(|(p, r)| (p, r.width, r.height)).collect()
    }
}

impl Drop for T {
    fn drop(&mut self) {
        self.ui.app.shutdown();
    }
}

const THREE: &str = "[layout]\nsplit = \"horizontal\"\nchildren = [\
    { size = 40, split = \"vertical\", children = [\
      { size = 50, name = \"one\", cmd = \"echo start-$((40+2))\" }, { size = 50, name = \"two\" }] },\
    { size = 60, name = \"three\", cmd = \"echo 한국어-$((1+1)); printf '\\\\033[31mred\\\\033[0m\\\\n'\" }]";

#[test]
fn command_line() {
    let named = |n: &str| Some(Command::Open(Source::Named(n.into())));
    let file = Some(Command::Open(Source::File("a b.toml".into())));
    assert_eq!(parse(&[]), Some(Command::Open(Source::Project)));
    assert_eq!((parse(&["work"]), parse(&["init"])), (named("work"), Some(Command::Init)));
    assert_eq!((parse(&["-f", "a b.toml"]), parse(&["--file", "a b.toml"])), (file, Some(Command::Open(Source::File("a b.toml".into())))));
    assert_eq!(parse(&["--help"]), Some(Command::Help));
    for bad in [&["-f"][..], &["-x"], &["a", "b"], &["init", "x"], &["-f", "a", "b"]] {
        assert_eq!(parse(bad), None, "{bad:?}");
    }
}

#[test]
fn starts_init_commands_and_focuses() {
    let mut t = T::new(THREE);
    t.see("start-42");
    t.until("wide text", |t| t.ui.app.panes[&2].screen().contents().contains("한국어-2"));
    let s = t.screen();
    assert!(s.contains("¹one") && s.contains("²two") && s.contains("³three"), "{s}");
    // color of "red" reaches the screen
    t.until("red", |t| {
        t.screen();
        let b = t.term.backend().buffer();
        (0..SIZE.0).any(|x| (0..SIZE.1).any(|y| b[(x, y)].symbol() == "r" && b[(x, y)].fg == ratatui::style::Color::Indexed(1)))
    });
    // digits are ordinary typing; after Mod they switch panels, once
    t.typing("echo 2$((1+1))3\n");
    t.see("223");
    assert_eq!(t.ui.app.focus(), 0);
    t.cmd('3');
    assert_eq!((t.ui.app.focus(), t.ui.app.mod_since.is_some()), (2, false));
    t.typing("echo to-$((3*3))\n");
    t.until("typed into panel 3", |t| t.ui.app.panes[&2].screen().contents().contains("to-9"));
}

#[test]
fn exit_codes_close_or_keep() {
    let mut t = T::new(THREE);
    t.see("start-42");
    t.typing("exit 3\n");
    t.see("exit code 3");
    assert_eq!(t.ui.app.panes.len(), 3);
    t.cmd('x');
    assert_eq!(t.sizes(), [(1, 40, 29), (2, 60, 29)]);
    // Git Bash may drop the first key after a resize (seen in a bare pty too), so spend an Enter on it.
    t.typing("\nexit\n");
    t.until("panel closes", |t| t.ui.app.panes.len() == 1);
    assert_eq!(t.sizes(), [(2, 100, 29)]);
    t.typing("\nexit\n");
    t.until("last panel quits", |t| t.ui.app.quit);
}

#[test]
fn mod_mode_commands() {
    let mut t = T::new(THREE);
    assert!(t.screen().contains("ctrl+shift: commands"));
    t.ui.handle(Msg::ModTap);
    let s = t.screen();
    assert!(s.contains("MOD") && s.contains("1-9 panel") && s.contains("esc leave"), "{s}");
    t.press(KeyCode::Esc);
    assert!(t.ui.app.mod_since.is_none());
    t.ui.handle(Msg::ModTap);
    t.ui.handle(Msg::ModTap);
    assert!(t.ui.app.mod_since.is_none(), "Mod again leaves");

    // cycling the animation stays in Mod mode, names the current one and wraps
    t.ui.handle(Msg::ModTap);
    for name in ["running", "rainbow", "dim", "none", "pulse"] {
        t.press(KeyCode::Char('a'));
        let s = t.screen();
        assert!(s.contains(&format!("a {name}")) && s.contains("esc leave"), "{name}: {s}");
    }
    t.press(KeyCode::Esc);

    // resize keeps the mode, the next command ends it
    t.ui.handle(Msg::ModTap);
    t.press(KeyCode::Right);
    t.press(KeyCode::Right);
    t.press(KeyCode::Down);
    assert!(t.ui.app.mod_since.is_some());
    assert_eq!(t.sizes(), [(0, 44, 16), (1, 44, 13), (2, 56, 29)]);
    let (rows, cols) = t.ui.app.panes[&0].screen().size();
    assert_eq!((cols.get(), rows.get()), (42, 14), "the program gets the new size");
    t.press(KeyCode::Char('z'));
    assert!(t.ui.app.mod_since.is_none());
    assert_eq!(t.sizes(), [(0, 100, 29)]);
    t.cmd('2');
    assert_eq!((t.ui.app.focus(), t.sizes().len()), (1, 3), "switching restores");

    t.cmd('\\');
    t.cmd('-');
    assert_eq!((t.sizes().len(), t.ui.app.focus()), (5, 4));
    assert_eq!(t.ui.app.panes[&4].spec.cmd, None);
    t.cmd('x');
    t.cmd('x');
    assert_eq!(t.sizes().len(), 3);

    t.cmd('?');
    assert!(t.screen().contains("split right / down"));
    t.press(KeyCode::Char('q'));
    assert_eq!((t.ui.app.popup, t.ui.app.quit), (None, false), "any key closes help");
    t.cmd('q');
    assert_eq!(t.ui.app.popup, Some(Popup::Quit));
    t.press(KeyCode::Char('n'));
    assert!(!t.ui.app.quit);
    t.cmd('q');
    t.press(KeyCode::Char('y'));
    assert!(t.ui.app.quit);
}

#[test]
fn sticky_and_ordinary_mod_key() {
    let mut t = T::new("[mod]\nsticky = true\nkey = \"f12\"\n[layout]\nsplit = \"horizontal\"\nchildren = [{ size = 50 }, { size = 50 }]");
    t.press(KeyCode::F(12));
    t.press(KeyCode::Char('2'));
    t.press(KeyCode::Char('1'));
    assert!(t.ui.app.mod_since.is_some() && t.ui.app.focus() == 0);
    t.press(KeyCode::F(12));
    assert!(t.ui.app.mod_since.is_none());
}

#[test]
fn tabs() {
    let mut t = T::new("[layout]\nsplit = \"tabs\"\nchildren = [{ title = \"First\", name = \"a\" }, { title = \"Second\", cmd = \"echo tab-$((1+1))\" }]");
    t.until("hidden tab starts too", |t| t.ui.app.panes[&1].screen().contents().contains("tab-2"));
    assert!(t.screen().contains(" First │ Second "));
    t.cmd(']');
    assert_eq!(t.ui.app.tab, 1);
    assert!(t.screen().contains("tab-2"));
    t.mouse(MouseEventKind::Down(MouseButton::Left), 3, SIZE.1 - 1);
    assert_eq!(t.ui.app.tab, 0);
    t.cmd('x');
    assert_eq!((t.ui.app.tabs.len(), t.ui.app.focus(), t.ui.app.quit), (1, 1, false));
}

#[test]
fn mouse() {
    use MouseEventKind::*;
    let left = MouseButton::Left;
    let mut t = T::new(THREE);
    t.see("start-42");
    t.mouse(Moved, 70, 5);
    assert_eq!(t.ui.app.focus(), 2, "hover focuses");
    t.ui.handle(Msg::ModTap);
    t.mouse(Moved, 5, 5);
    assert_eq!(t.ui.app.focus(), 2, "not in Mod mode");
    t.ui.handle(Msg::ModTap);

    // drag the border between the columns
    t.mouse(Down(left), 40, 20);
    t.mouse(Drag(left), 50, 20);
    assert_eq!((t.sizes()[2].1, t.ui.app.panes[&2].screen().size().1.get()), (50, 58), "the program is resized on release");
    t.mouse(Up(left), 50, 20);
    assert_eq!((t.sizes()[2], t.ui.app.panes[&2].screen().size().1.get()), ((2, 50, 29), 48));

    // select "start-42" (its own output line) and copy
    let s = t.screen();
    let y = s.lines().position(|l| l.contains("┃start-42") || l.contains("│start-42")).expect(&s) as u16;
    t.mouse(Down(left), 1, y);
    t.mouse(Drag(left), 8, y);
    assert_eq!(t.ui.app.focus(), 0);
    t.mouse(Up(left), 8, y);
    assert_eq!(t.ui.app.take_clipboard(), [tui_workspace_core::select::base64(b"start-42")]);

    // wheel shows history, typing returns
    t.typing("\nseq 100 160\n"); // Enter first: see exit_codes_close_or_keep
    // both: after a resize bash may redraw the typed command with its "160" at the start of a line
    t.until("seq done", |t| t.screen().contains("┃159") && t.screen().contains("┃160"));
    assert!(!t.screen().contains("│120") && !t.screen().contains("┃120"));
    (0..11).for_each(|_| t.mouse(ScrollUp, 5, 5));
    assert!(t.ui.app.panes[&0].screen().scrollback() == 33 && t.screen().contains("┃120"), "{}", t.screen());
    t.typing("x");
    assert_eq!(t.ui.app.panes[&0].screen().scrollback(), 0);
}

#[test]
fn clear_only_the_focused_panel() {
    let mut t = T::new(THREE);
    t.see("start-42");
    t.until("panel 3", |t| t.ui.app.panes[&2].screen().contents().contains("한국어-2"));
    t.typing("seq 100 160\n");
    // the prompt too: a newline still on its way would scroll a line into the cleared history
    t.until("seq done, prompt back", |t| {
        let text = t.ui.app.panes[&0].screen().contents();
        text.contains("\n160\n") && text.trim_end().ends_with('$')
    });
    t.ui.handle(Msg::Cleared);
    t.until("only a prompt left, on top", |t| {
        let s = t.ui.app.panes[&0].screen();
        let text = s.contents();
        text.starts_with("bash-") && text.trim_end().ends_with('$') && text.trim_end().lines().count() == 1 && s.cursor_position().0 == 0 && s.scrollback_len() == 0
    });
    assert!(t.ui.app.panes[&2].screen().contents().contains("한국어-2"), "other panels stay");
    // a program that ignores Ctrl+L is wiped too, and its next output shows
    t.typing("echo old-$((1+1)); read x; echo new-$((1+1))\n");
    t.see("old-2");
    t.cmd('k'); // the same from Mod mode
    assert!(t.ui.app.mod_since.is_none());
    assert!(!t.screen().contains("old-2"));
    t.typing("\n");
    t.see("new-2");
}

#[test]
fn paste_reaches_the_program() {
    let mut t = T::new("[layout]\ncmd = \"cat -v\"");
    t.see("cat -v");
    t.ui.handle(Msg::Input(Event::Paste("p-one\np-two\n".into())));
    t.until("both lines echoed by cat", |t| t.screen().matches("p-two").count() == 2 && t.screen().matches("p-one").count() == 2);
}

#[test]
fn a_shell_that_cannot_start_says_so() {
    let mut t = T::new("[layout]\nshell = \"no-such-shell-xyz\"");
    assert!(t.screen().contains("cannot start no-such-shell-xyz"));
    t.typing("x\n"); // goes nowhere, does not panic
}

#[test]
fn a_modifier_alone_is_no_key() {
    let mut t = T::new("[layout]\ncmd = \"echo start-$((40+2))\"");
    t.see("start-42");
    let y = t.screen().lines().position(|l| l.contains("┃start-42")).unwrap() as u16;
    t.mouse(MouseEventKind::Down(MouseButton::Left), 1, y);
    t.mouse(MouseEventKind::Drag(MouseButton::Left), 8, y);
    for code in [KeyCode::Modifier(ModifierKeyCode::LeftShift), KeyCode::CapsLock] {
        t.press(code);
        assert!(t.ui.app.selection.is_some());
        t.cmd('q');
        t.press(code);
        assert_eq!(t.ui.app.popup, Some(Popup::Quit));
        t.press(KeyCode::Esc);
    }
    t.cmd('q');
    t.press(KeyCode::Modifier(ModifierKeyCode::LeftShift));
    t.press(KeyCode::Char('Y'));
    assert!(t.ui.app.quit);
}

#[test]
fn a_paste_is_never_a_command() {
    let mut t = T::new(THREE);
    t.ui.handle(Msg::ModTap);
    t.ui.handle(Msg::Input(Event::Paste("x".into())));
    assert_eq!((t.ui.app.panes.len(), t.ui.app.mod_since.is_some()), (3, true));
    t.press(KeyCode::Char('q'));
    t.ui.handle(Msg::Input(Event::Paste("y".into())));
    assert_eq!((t.ui.app.popup, t.ui.app.quit), (Some(Popup::Quit), false));
}

#[test]
fn hints_and_help_fit_a_small_window() {
    let tabs = "[keys]\nclose = [\"x\", \"w\"]\n[layout]\nsplit = \"tabs\"\nchildren = [{ title = \"A\" }, { title = \"B\" }]";
    for layout in [THREE, tabs] {
        let mut t = T::sized(layout, (80, 24));
        t.screen();
        let before = t.sizes();
        t.ui.handle(Msg::ModTap);
        let s = t.screen();
        let rows: Vec<&str> = s.lines().collect();
        assert!(rows[22].starts_with(" MOD  1-9 panel") && rows[23].contains("q quit  esc leave"), "{s}");
        assert_eq!(t.sizes(), before);
        t.press(KeyCode::Char('?'));
        let s = t.screen();
        assert!(s.contains("Tap ctrl+shift") && s.contains("drag border  resize") && s.contains("╯"), "{s}");
        assert_eq!(s.contains("w x "), layout == tabs, "all keys: {s}");
    }
}

#[test]
fn a_long_title_is_not_covered() {
    let name = "n".repeat(85);
    let mut t = T::new(&format!("[layout]\nname = \"{name}\""));
    let s = t.screen();
    let bar = s.lines().last().unwrap();
    assert!(bar.contains(&name) && !bar.contains("commands"), "{bar}");
}

#[test]
fn a_full_history_drops_the_selection() {
    let mut t = T::new("scrollback = 50\n[layout]\nsplit = \"horizontal\"\nchildren = [{ size = 50, name = \"a\" }, { size = 50, name = \"b\" }]");
    let output = |id, lines: usize, t: &mut T| t.ui.handle(Msg::Pane(PaneEvent::Output(id, "line\r\n".repeat(lines).into_bytes())));
    let left = MouseButton::Left;
    t.mouse(MouseEventKind::Down(left), 1, 3);
    t.mouse(MouseEventKind::Drag(left), 4, 3);
    output(0, 40, &mut t);
    assert!(t.ui.app.selection.is_some(), "history not full yet");
    output(1, 200, &mut t);
    assert!(t.ui.app.selection.is_some(), "another panel");
    output(0, 100, &mut t);
    assert!(t.ui.app.selection.is_none());
}
