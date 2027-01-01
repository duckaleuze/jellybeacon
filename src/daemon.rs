//! The background process: the worker, the tray icon, and the socket used by
//! settings windows and by further launches of the program.
//!
//! The settings window is a process of its own, so that all the memory needed
//! for graphics is given back once it is closed.
//!
//! Messages are single lines. To the background process: `show`, `connect`,
//! `disconnect`, `reload`, `quit`, and `window` to receive messages. To a
//! window: `log LEVEL MESSAGE`, `connected BOOL`, `tray BOOL`, `config` when
//! the settings file has changed, `focus` and `close`.

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;

use crate::config::Config;
use crate::log::{self, error, info, warning};
use crate::presence;
use crate::signal::{Exit, Signal};
use crate::{Options, autostart};

enum Event {
    Connect,
    Disconnect,
    Toggle,
    Reload,
    Show(Option<String>),
    ToggleWindow(Option<String>),
    Window(Sender<String>),
    WindowClosed,
    Tray(bool),
    WorkerEnded(u64, Exit),
    Quit,
}

pub fn socket_path() -> io::Result<PathBuf> {
    // This directory is private to the user, unlike /tmp.
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set; try --headless"))?;
    Ok(PathBuf::from(dir).join("jellybeacon.sock"))
}

pub fn run(options: Options) -> ExitCode {
    let listener = match socket_path().and_then(|path| listen(&path)) {
        Ok(Some(listener)) => listener,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("jellybeacon: {e}");
            return ExitCode::FAILURE;
        }
    };
    let (events, inbox) = mpsc::channel();
    {
        let events = events.clone();
        thread::spawn(move || accept(&listener, &events));
    }
    Daemon {
        options,
        events,
        worker: None,
        workers: 0,
        window_open: false,
        tray: None,
        tray_works: false,
    }
    .run(&inbox)
}

/// Listen on the socket, unless the program runs already. In that case, ask
/// it to show its window.
fn listen(path: &Path) -> io::Result<Option<UnixListener>> {
    if let Ok(mut other) = UnixStream::connect(path) {
        other.write_all(b"show\n")?;
        return Ok(None);
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(Some(listener))
}

fn accept(listener: &UnixListener, events: &Sender<Event>) {
    for stream in listener.incoming().flatten() {
        let events = events.clone();
        thread::spawn(move || {
            let _ = serve(stream, &events);
        });
    }
}

fn serve(stream: UnixStream, events: &Sender<Event>) -> io::Result<()> {
    let mut output = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let event = match line?.as_str() {
            "show" => Event::Show(None),
            "connect" => Event::Connect,
            "disconnect" => Event::Disconnect,
            "reload" => Event::Reload,
            "quit" => Event::Quit,
            "window" => {
                let (sender, lines) = mpsc::channel::<String>();
                let mut output = output.try_clone()?;
                thread::spawn(move || {
                    for line in lines {
                        if writeln!(output, "{line}").is_err() {
                            break;
                        }
                    }
                });
                Event::Window(sender)
            }
            _ => {
                output.write_all(b"unknown command\n")?;
                continue;
            }
        };
        if events.send(event).is_err() {
            break;
        }
    }
    Ok(())
}

struct Worker {
    id: u64,
    signal: Arc<Signal>,
    thread: JoinHandle<()>,
}

struct Daemon {
    options: Options,
    events: Sender<Event>,
    worker: Option<Worker>,
    workers: u64,
    window_open: bool,
    tray: Option<Handle<Tray>>,
    tray_works: bool,
}

impl Daemon {
    fn run(mut self, inbox: &Receiver<Event>) -> ExitCode {
        let config = match self.load() {
            Ok(config) => config,
            Err(e) => {
                error!("Cannot Read INI Config: {e}");
                return ExitCode::FAILURE;
            }
        };
        let tray = Tray {
            events: self.events.clone(),
            connected: false,
            window_open: false,
            icons: [
                load_icon(include_bytes!("../assets/tray.png")),
                load_icon(include_bytes!("../assets/tray_active.png")),
            ],
        };
        // The desktop may still be starting up, so don't insist on a tray.
        match tray.assume_sni_available(true).spawn() {
            Ok(handle) => {
                self.tray = Some(handle);
                self.tray_works = true;
            }
            Err(e) => warning!("No System Tray ({e})"),
        }

        if config.host.is_empty() {
            info!("Enter Host and Click Connect");
            self.show_window(None);
        } else {
            self.connect();
            if !config.start_minimized || !self.tray_works {
                self.show_window(None);
            }
        }

        for event in inbox {
            match event {
                Event::Connect => self.connect(),
                Event::Disconnect => self.disconnect(),
                Event::Toggle if self.worker.is_some() => self.disconnect(),
                Event::Toggle => self.connect(),
                Event::Reload if self.worker.is_some() => self.restart(),
                Event::Reload => {
                    if let Err(e) = self.load() {
                        error!("Cannot Read INI Config: {e}");
                    }
                }
                Event::Show(token) => self.show_window(token),
                Event::ToggleWindow(_) if self.window_open => log::broadcast("close"),
                Event::ToggleWindow(token) => self.show_window(token),
                Event::Window(window) => {
                    let _ = window.send(format!("tray {}", self.tray_works));
                    let _ = window.send(format!("connected {}", self.worker.is_some()));
                    log::subscribe(window);
                }
                Event::WindowClosed => {
                    self.window_open = false;
                    self.update_tray();
                }
                Event::Tray(works) => {
                    self.tray_works = works;
                    log::broadcast(&format!("tray {works}"));
                }
                Event::WorkerEnded(id, exit) => {
                    if self.worker.as_ref().is_some_and(|worker| worker.id == id) {
                        if exit == Exit::Failed {
                            error!("RPC Stopped Because of an Error");
                        }
                        self.worker = None;
                        self.update_state();
                        if exit == Exit::Failed && !self.window_open {
                            self.show_window(None);
                        }
                    }
                }
                Event::Quit => break,
            }
        }
        // Closing the connection also makes Discord clear the activity.
        log::broadcast("close");
        if let Some(tray) = &self.tray {
            tray.shutdown().wait();
        }
        if let Ok(path) = socket_path() {
            let _ = fs::remove_file(path);
        }
        ExitCode::SUCCESS
    }

    /// Read the settings, and apply those for the log.
    fn load(&self) -> io::Result<Config> {
        let config = Config::load(&self.options.ini_path, &self.options.overrides)?;
        log::configure(&config, &self.options.log_path);
        Ok(config)
    }

    fn connect(&mut self) {
        if self.worker.is_none() {
            self.start(None);
        }
        self.update_state();
    }

    fn disconnect(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.signal.stop();
            info!("RPC Stopped");
        }
        self.update_state();
    }

    fn restart(&mut self) {
        let previous = self.worker.take().map(|worker| {
            worker.signal.stop();
            worker.thread
        });
        self.start(previous);
        self.update_state();
    }

    fn start(&mut self, previous: Option<JoinHandle<()>>) {
        let config = match self.load() {
            Ok(config) => config,
            Err(e) => {
                error!("Cannot Read INI Config: {e}");
                return;
            }
        };
        self.workers += 1;
        let id = self.workers;
        let signal = Arc::new(Signal::default());
        let events = self.events.clone();
        let ini_path = self.options.ini_path.clone();
        let worker_signal = signal.clone();
        let thread = thread::spawn(move || {
            if let Some(previous) = previous {
                let _ = previous.join();
            }
            // Also report if it panics.
            let mut report = Report(events, id, Some(Exit::Failed));
            report.2 = Some(presence::run(config, &ini_path, &worker_signal));
            worker_signal.stop();
        });
        self.worker = Some(Worker { id, signal, thread });
    }

    fn update_state(&self) {
        log::broadcast(&format!("connected {}", self.worker.is_some()));
        self.update_tray();
    }

    fn update_tray(&self) {
        let (connected, window_open) = (self.worker.is_some(), self.window_open);
        if let Some(tray) = &self.tray {
            tray.update(|tray| {
                tray.connected = connected;
                tray.window_open = window_open;
            });
        }
    }

    fn show_window(&mut self, token: Option<String>) {
        if self.window_open {
            log::broadcast("focus");
            return;
        }
        let command = autostart::current_exe().and_then(|exe| {
            let mut command = Command::new(exe);
            command
                .arg("--settings")
                .arg("--ini-path")
                .arg(&self.options.ini_path)
                .arg("--log-path")
                .arg(&self.options.log_path);
            if let Some(token) = token {
                // Lets the window come to the front on Wayland.
                command.env("XDG_ACTIVATION_TOKEN", token);
            }
            command.spawn()
        });
        match command {
            Ok(mut child) => {
                self.window_open = true;
                self.update_tray();
                let events = self.events.clone();
                thread::spawn(move || {
                    let _ = child.wait();
                    let _ = events.send(Event::WindowClosed);
                });
            }
            Err(e) => error!("Cannot Open Settings Window: {e}"),
        }
    }
}

struct Report(Sender<Event>, u64, Option<Exit>);

impl Drop for Report {
    fn drop(&mut self) {
        if let Some(exit) = self.2.take() {
            let _ = self.0.send(Event::WorkerEnded(self.1, exit));
        }
    }
}

struct Tray {
    events: Sender<Event>,
    connected: bool,
    window_open: bool,
    icons: [Option<ksni::Icon>; 2],
}

impl Tray {
    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "jellybeacon".to_owned()
    }

    fn title(&self) -> String {
        "Jellybeacon".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons[usize::from(self.connected)]
            .iter()
            .cloned()
            .collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Jellybeacon".to_owned(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, token: Option<String>) {
        self.send(Event::Show(token));
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let connect = if self.connected {
            "Disconnect"
        } else {
            "Connect"
        };
        let window = if self.window_open {
            "Hide Window"
        } else {
            "Show Window"
        };
        vec![
            StandardItem {
                label: connect.to_owned(),
                activate: Box::new(|tray: &mut Self, _| tray.send(Event::Toggle)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: window.to_owned(),
                activate: Box::new(|tray: &mut Self, token| tray.send(Event::ToggleWindow(token))),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Quit Jellybeacon".to_owned(),
                activate: Box::new(|tray: &mut Self, _| tray.send(Event::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn tray_available(&self) {
        self.send(Event::Tray(true));
    }

    fn tray_unavailable(&self, _reason: ksni::Error) -> bool {
        self.send(Event::Tray(false));
        true
    }
}

/// Decode an 8-bit RGBA image into the ARGB that trays want.
fn load_icon(data: &'static [u8]) -> Option<ksni::Icon> {
    let mut reader = png::Decoder::new(io::Cursor::new(data)).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    Some(ksni::Icon {
        width: info.width as i32,
        height: info.height as i32,
        data: pixels,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn icons_load() {
        for data in [
            include_bytes!("../assets/tray.png").as_slice(),
            include_bytes!("../assets/tray_active.png").as_slice(),
        ] {
            let icon = super::load_icon(data).unwrap();
            assert_eq!(icon.data.len(), (icon.width * icon.height * 4) as usize);
        }
    }
}
