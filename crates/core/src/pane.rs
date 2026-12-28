//! One panel: a shell in a pseudo terminal, and the screen its output draws.
use crate::config::PaneSpec;
use crate::encode;
use crate::layout::PaneId;
use anyhow::Result;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::crossterm::event::{KeyEvent, KeyModifiers, MouseEventKind};
use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A program that began a synchronized update and never ended it does not freeze its panel for longer than this.
const SYNC_LIMIT: Duration = Duration::from_millis(150);

pub enum PaneEvent {
    Output(PaneId, Vec<u8>),
    /// The shell ended with this code.
    Exit(PaneId, u32),
}

/// Takes events from the panel's threads; may block when the app is behind.
pub type Sink = Arc<dyn Fn(PaneEvent) + Send + Sync>;

/// What the screen parser leaves to us.
#[derive(Default)]
struct Extra {
    /// Answers to terminal queries, to be written back. ConPTY asks for the cursor position before it starts.
    reply: Vec<u8>,
    sync: Option<Instant>,
    title: String,
    /// Base64 text the program put on the clipboard (OSC 52).
    clipboard: Vec<String>,
}

impl vt100::Callbacks for Extra {
    fn unhandled_csi(&mut self, s: &mut vt100::Screen, i1: Option<u8>, _: Option<u8>, params: &[&[u16]], c: char) {
        let first = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (i1, c, first) {
            (None, 'n', 6) => {
                let (row, col) = s.cursor_position();
                self.reply.extend(format!("\x1b[{};{}R", row + 1, col + 1).bytes());
            }
            (None, 'n', 5) => self.reply.extend(b"\x1b[0n"),
            (None, 'c', 0) => self.reply.extend(b"\x1b[?62;22c"),
            (Some(b'>'), 'c', 0) => self.reply.extend(b"\x1b[>0;0;0c"),
            (Some(b'?'), 'h', 2026) => self.sync = Some(Instant::now()),
            (Some(b'?'), 'l', 2026) => self.sync = None,
            _ => {}
        }
    }

    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.title = String::from_utf8_lossy(title).into_owned();
    }

    fn copy_to_clipboard(&mut self, _: &mut vt100::Screen, _: &[u8], data: &[u8]) {
        // Only base64 goes on to the real terminal, so a program cannot smuggle other sequences through.
        if let Ok(s) = std::str::from_utf8(data)
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
        {
            self.clipboard.push(s.to_string());
        }
    }
}

/// The live side: gone once closed, absent when the shell could not start.
struct Pty {
    master: Box<dyn MasterPty + Send>,
    /// To the writer thread, so a program that does not read its input never blocks the app.
    input: mpsc::Sender<Vec<u8>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
}

pub struct Pane {
    pub spec: PaneSpec,
    parser: vt100::Parser<Extra>,
    pty: Option<Pty>,
    /// The init command until the shell shows its first output.
    init: Option<String>,
    /// Why nothing runs here any more.
    pub ended: Option<String>,
}

fn nz(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap_or(NonZeroU16::MIN)
}

fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 }
}

fn start(id: PaneId, spec: &PaneSpec, rows: u16, cols: u16, sink: Sink) -> Result<Pty> {
    let pair = native_pty_system().openpty(pty_size(rows, cols))?;
    let mut cmd = CommandBuilder::new(&spec.shell[0]);
    cmd.args(&spec.shell[1..]);
    cmd.cwd(&spec.cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    let mut child = pair.slave.spawn_command(cmd)?;
    drop(pair.slave);
    let killer = child.clone_killer();
    let mut reader = pair.master.try_clone_reader()?;
    let mut writer = pair.master.take_writer()?;
    let (input, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        while let Ok(b) = rx.recv() {
            if writer.write_all(&b).and_then(|_| writer.flush()).is_err() {
                break;
            }
        }
    });
    let out = sink.clone();
    std::thread::spawn(move || {
        let mut buf = [0; 16 * 1024];
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            out(PaneEvent::Output(id, buf[..n].to_vec()));
        }
    });
    // On Windows the reader sees no end of file while the pseudo console is open, so wait for the shell itself.
    std::thread::spawn(move || {
        let code = child.wait().map_or(1, |s| s.exit_code());
        sink(PaneEvent::Exit(id, code));
    });
    Ok(Pty { master: pair.master, input, killer })
}

impl Pane {
    pub fn new(id: PaneId, spec: PaneSpec, rows: u16, cols: u16, scrollback: usize, sink: Sink) -> Self {
        let parser = vt100::Parser::new_with_callbacks(nz(rows), nz(cols), scrollback, Extra::default());
        let (pty, ended) = match start(id, &spec, rows, cols, sink) {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(format!("cannot start {}: {e:#}", spec.shell[0]))),
        };
        Self { init: spec.cmd.clone(), spec, parser, pty, ended }
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    pub fn screen_mut(&mut self) -> &mut vt100::Screen {
        self.parser.screen_mut()
    }

    pub fn title(&self) -> &str {
        match &self.spec.name {
            Some(n) => n,
            None => &self.parser.callbacks().title,
        }
    }

    /// In the middle of a synchronized update: drawing now would show half a frame.
    pub fn syncing(&self) -> bool {
        self.parser.callbacks().sync.is_some_and(|t| t.elapsed() < SYNC_LIMIT)
    }

    pub fn output(&mut self, data: &[u8]) {
        self.parser.process(data);
        let reply = std::mem::take(&mut self.parser.callbacks_mut().reply);
        if !reply.is_empty() {
            self.send(reply);
        }
        if let Some(cmd) = self.init.take() {
            self.send(format!("{cmd}\r").into_bytes());
        }
    }

    pub fn take_clipboard(&mut self) -> Vec<String> {
        std::mem::take(&mut self.parser.callbacks_mut().clipboard)
    }

    pub fn send(&self, data: Vec<u8>) {
        if let Some(p) = self.pty.as_ref().filter(|_| self.ended.is_none()) {
            let _ = p.input.send(data);
        }
    }

    /// Typing goes back to the live screen first.
    pub fn key(&mut self, ev: &KeyEvent) {
        let bytes = encode::key(ev, self.screen().application_cursor());
        if !bytes.is_empty() {
            self.screen_mut().set_scrollback(0);
            self.send(bytes);
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.screen_mut().set_scrollback(0);
        self.send(encode::paste(text, self.screen().bracketed_paste()));
    }

    /// Wipe screen and history, then ask the program to redraw (Ctrl+L: shells put the prompt on top). Programs that
    /// ignore it go on from where their cursor is.
    pub fn clear(&mut self) {
        self.parser.process(b"\x1b[2J");
        self.screen_mut().set_scrollback(0);
        self.screen_mut().clear_scrollback();
        self.send(b"\x0c".to_vec());
    }

    /// Does the program take mouse events itself?
    pub fn wants_mouse(&self) -> bool {
        self.ended.is_none() && self.screen().mouse_protocol_mode() != vt100::MouseProtocolMode::None
    }

    pub fn mouse(&self, kind: MouseEventKind, mods: KeyModifiers, x: u16, y: u16) {
        let s = self.screen();
        if let Some(b) = encode::mouse(kind, mods, x, y, s.mouse_protocol_mode(), s.mouse_protocol_encoding()) {
            self.send(b);
        }
    }

    /// Wheel over a program without mouse support: arrow keys on the alternate screen (as terminals do),
    /// else the panel's history. Positive = towards older lines.
    pub fn scroll(&mut self, lines: i32) {
        if self.screen().alternate_screen() {
            use ratatui::crossterm::event::KeyCode;
            let code = if lines > 0 { KeyCode::Up } else { KeyCode::Down };
            for _ in 0..lines.abs() {
                self.key(&KeyEvent::new(code, KeyModifiers::NONE));
            }
        } else {
            let at = self.screen().scrollback().saturating_add_signed(lines as isize);
            self.screen_mut().set_scrollback(at);
        }
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        if self.screen().size() == (nz(rows), nz(cols)) {
            return;
        }
        self.parser.set_size(nz(rows), nz(cols));
        if let Some(p) = &self.pty {
            let _ = p.master.resize(pty_size(rows, cols));
        }
    }

    /// End the shell and everything on its terminal. Closing a pseudo console can wait for its output to be
    /// read, so it happens on its own thread; join the handle before the app exits.
    pub fn kill(&mut self) -> Option<JoinHandle<()>> {
        let mut pty = self.pty.take()?;
        Some(std::thread::spawn(move || {
            drop(pty.input);
            drop(pty.master); // hangs up: programs in the panel get the close event / SIGHUP
            let _ = pty.killer.kill();
        }))
    }
}
