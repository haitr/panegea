//! `workspace [layout | init | -f file]` (installed name): opens the panels described in a TOML file. This file owns the terminal and the event
//! loop; state lives in `tui_workspace_core::app`.
mod anim;
mod draw;
mod hosts;
mod init;
mod platform;
mod statusbar;
mod tap;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result};
use ratatui::crossterm::event::{Event, MouseButton, MouseEventKind};
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use ratatui::crossterm::{execute, queue};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tui_workspace_core::app::App;
use tui_workspace_core::config::{Config, Project, Source, user_dir};
use tui_workspace_core::pane::PaneEvent;
use tui_workspace_core::template;

enum Msg {
    Input(Event),
    ModTap,
    /// The terminal wiped the window (only `platform::windows` can tell).
    #[allow(dead_code)] // never sent on macOS and Linux
    Cleared,
    Pane(PaneEvent),
}

/// Longest time spent on queued events before drawing again, so a flood of output still shows.
const BATCH: Duration = Duration::from_millis(12);

const USAGE: &str = "\
Usage:
  workspace              open ./.workspace.toml, else the layout set in the user config.toml, else ask
  workspace <layout>     open a layout from the user config folder
  workspace -f <file>    open any layout file
  workspace init         choose a layout, save it as ./.workspace.toml and open it

`file = \"...\"` in the user config.toml changes the name .workspace.toml.";

#[derive(Debug, PartialEq)]
enum Command {
    Open(Source),
    Init,
    Help,
}

/// `None`: not understood.
fn parse(args: &[&str]) -> Option<Command> {
    Some(match args {
        [] => Command::Open(Source::Project),
        ["-h" | "--help"] => Command::Help,
        ["init"] => Command::Init,
        ["-f" | "--file", file] => Command::Open(Source::File(PathBuf::from(file))),
        [name] if !name.starts_with('-') => Command::Open(Source::Named(name.to_string())),
        _ => return None,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match parse(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Some(Command::Open(source)) => open(source),
        Some(Command::Init) => init(),
        Some(Command::Help) => return println!("{USAGE}"),
        None => {
            eprintln!("{USAGE}");
            std::process::exit(1);
        }
    };
    if let Err(e) = result {
        eprintln!("workspace: {e:#}");
        std::process::exit(1);
    }
}

/// The shell a layout must name itself, as the user's config.toml has none.
fn missing_shell(project: &Project) -> Option<Vec<String>> {
    (!project.has_shell).then(platform::detect_shell)
}

/// Opens a layout; without any, asks whether to create one. Without a terminal to ask in, `start` reports the error.
fn open(source: Source) -> Result<()> {
    if source == Source::Project && init::can_ask() {
        let project = Project::find(&std::env::current_dir()?, user_dir().as_deref())?;
        if project.missing {
            return match init::ask_missing(&project)? {
                Some(init::Missing::Create) => init(),
                Some(init::Missing::Default) => start(Source::Text(template::DEFAULT.file(missing_shell(&project)))),
                None => Ok(()),
            };
        }
    }
    start(source)
}

/// Lets the user choose a layout, writes the project file and opens it.
fn init() -> Result<()> {
    let project = Project::find(&std::env::current_dir()?, user_dir().as_deref())?;
    let Some(template) = init::pick(&project)? else { return Ok(()) };
    let file = project.file.display();
    std::fs::write(&project.file, template.file(missing_shell(&project))).with_context(|| format!("writing {file}"))?;
    println!("Wrote {file}");
    start(Source::Project)
}

fn start(source: Source) -> Result<()> {
    // Everything that can fail on bad input comes before the terminal changes, so errors print normally.
    let cfg = Config::load(&std::env::current_dir()?, user_dir().as_deref(), source)?;
    let host = hosts::current();
    let mut terminal = ratatui::try_init()?; // its panic hook restores raw mode + alt screen
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        platform::restore(host);
        hook(info);
    }));
    let result = platform::setup(cfg.mod_key, host).and_then(|_| run(&mut terminal, cfg, host));
    platform::restore(host);
    ratatui::restore();
    result
}

struct Ui {
    app: App,
    /// Tab titles from the last draw: (tab, first column, end column), and the status bar's row.
    tabs: Vec<(usize, u16, u16)>,
    bar: u16,
    /// The window no longer shows what was drawn: draw everything again.
    redraw: bool,
}

impl Ui {
    fn new(app: App) -> Self {
        Self { app, tabs: Vec::new(), bar: 0, redraw: false }
    }

    fn draw(&mut self, f: &mut ratatui::Frame) {
        self.bar = draw::areas(f.area()).1.y;
        self.tabs = draw::draw(f, &mut self.app);
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::ModTap => self.app.mod_key(),
            Msg::Cleared => {
                self.redraw = true;
                self.app.cleared();
            }
            Msg::Pane(ev) => self.app.event(ev),
            Msg::Input(Event::Key(k)) => self.app.key(k),
            Msg::Input(Event::Paste(s)) => self.app.paste(&s),
            Msg::Input(Event::Mouse(m)) => {
                if m.row == self.bar && m.kind == MouseEventKind::Down(MouseButton::Left) && self.app.popup.is_none() {
                    if let Some(&(i, ..)) = self.tabs.iter().find(|(_, a, b)| (*a..*b).contains(&m.column)) {
                        self.app.set_tab(i);
                    }
                } else {
                    self.app.mouse(m);
                }
            }
            Msg::Input(_) => {}
        }
    }
}

fn run(terminal: &mut ratatui::DefaultTerminal, cfg: Config, host: &'static dyn hosts::Host) -> Result<()> {
    let (tx, rx) = sync_channel(256);
    let focused = Arc::new(AtomicBool::new(true));
    let drawn = Arc::new(Mutex::new((0, 0)));
    platform::watch(cfg.mod_key, host, &focused, &drawn, &tx);
    let (input, key) = (tx.clone(), cfg.mod_key);
    std::thread::spawn(move || platform::read_input(input, focused, key));
    let area = draw::areas(terminal.get_frame().area()).0;
    let app = App::new(cfg, area, Arc::new(move |ev| drop(tx.send(Msg::Pane(ev)))));
    let mut ui = Ui::new(app);
    let result = events(terminal, &mut ui, &rx, &drawn);
    // Panels still print while they end: take it, or their threads block and closing waits for them.
    std::thread::spawn(move || while rx.recv().is_ok() {});
    ui.app.shutdown();
    result
}

fn events(terminal: &mut ratatui::DefaultTerminal, ui: &mut Ui, rx: &Receiver<Msg>, drawn: &Mutex<(u16, u16)>) -> Result<()> {
    loop {
        let mut out = std::io::stdout();
        queue!(out, BeginSynchronizedUpdate)?;
        // Held while drawing, so the wiped-window check never looks at half a frame.
        let mut size = drawn.lock().unwrap_or_else(|e| e.into_inner());
        if std::mem::take(&mut ui.redraw) {
            terminal.clear()?;
        }
        let area = terminal.draw(|f| ui.draw(f))?.area;
        *size = (area.width, area.height);
        for text in ui.app.take_clipboard() {
            write!(out, "\x1b]52;c;{text}\x07")?;
        }
        execute!(out, EndSynchronizedUpdate)?;
        drop(size);

        // Sleep until something happens; only a running animation needs a clock.
        let animated = ui.app.mod_since.is_some() && anim::moves(ui.app.cfg.animation);
        let first = if animated {
            rx.recv_timeout(anim::FRAME)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match first {
            Ok(m) => ui.handle(m),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        let start = Instant::now();
        while !ui.app.quit {
            // Half a synchronized frame waits for its rest a little longer.
            let left = if ui.app.rects().iter().any(|(id, _)| ui.app.panes.get(id).is_some_and(|p| p.syncing())) {
                BATCH.saturating_sub(start.elapsed())
            } else {
                Duration::ZERO
            };
            match rx.recv_timeout(left) {
                Ok(m) => ui.handle(m),
                Err(_) => break,
            }
            if start.elapsed() > BATCH {
                break;
            }
        }
        if ui.app.quit {
            return Ok(());
        }
    }
}
