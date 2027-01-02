//! The background process: the worker, the tray icon, and the connection used by
//! settings windows and by further launches of the program.
//!
//! The settings window is a process of its own, so that all the memory needed
//! for graphics is given back once it is closed.
//!
//! Messages are single lines. To the background process: `show`, `connect`,
//! `disconnect`, `reload`, `quit`, and `window` to receive messages. To a
//! window: `log LEVEL MESSAGE`, `connected BOOL`, `tray BOOL`, `config` when
//! the settings file has changed, `focus` and `close`.

use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::config::Config;
use crate::link::{self, Listener, Reader, Writer};
use crate::log::{self, error, info, warning};
use crate::presence;
use crate::signal::{Exit, Signal};
use crate::system;
use crate::tray::{self, Tray};
use crate::{Options, autostart};

pub enum Event {
    Connect,
    Disconnect,
    Toggle,
    Reload,
    Show(Option<String>),
    ToggleWindow(Option<String>),
    Window(Sender<String>),
    WindowClosed,
    /// Whether the desktop has a place for the icon.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Tray(bool),
    WorkerEnded(u64, Exit),
    Quit,
}

pub fn run(options: Options) -> ExitCode {
    let listener = match listen() {
        Ok(Some(listener)) => listener,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            system::show_error(&e.to_string());
            return ExitCode::FAILURE;
        }
    };
    let (events, inbox) = mpsc::channel();
    {
        let events = events.clone();
        thread::spawn(move || accept(&listener, &events));
    }
    tray::run(events.clone(), move |tray| {
        let error = tray.as_ref().err().cloned();
        let daemon = Daemon {
            options,
            events,
            worker: None,
            workers: 0,
            window_open: false,
            tray_works: tray.is_ok(),
            tray: tray.ok(),
        };
        daemon.run(&inbox, error)
    })
}

/// Listen for others, unless the program runs already. In that case, ask it to
/// show its window.
fn listen() -> io::Result<Option<Listener>> {
    if let Ok((_, mut other)) = link::connect() {
        system::allow_focus();
        other.write_all(b"show\n")?;
        other.flush()?;
        return Ok(None);
    }
    link::listen().map(Some)
}

fn accept(listener: &Listener, events: &Sender<Event>) {
    loop {
        let Ok((input, output)) = listener.accept() else {
            // Out of files, for example. Don't try again at full speed.
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        let events = events.clone();
        thread::spawn(move || {
            let _ = serve(input, output, &events);
        });
    }
}

fn serve(input: Reader, output: Writer, events: &Sender<Event>) -> io::Result<()> {
    let mut output = Some(output);
    for line in BufReader::new(input).lines() {
        let event = match line?.as_str() {
            "show" => Event::Show(None),
            "connect" => Event::Connect,
            "disconnect" => Event::Disconnect,
            "reload" => Event::Reload,
            "quit" => Event::Quit,
            "window" => {
                let Some(mut output) = output.take() else {
                    continue;
                };
                let (sender, lines) = mpsc::channel::<String>();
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
                if let Some(output) = &mut output {
                    output.write_all(b"unknown command\n")?;
                }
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
    tray: Option<Tray>,
    tray_works: bool,
}

impl Daemon {
    fn run(mut self, inbox: &Receiver<Event>, tray_error: Option<String>) -> ExitCode {
        let config = match self.load() {
            Ok(config) => config,
            Err(e) => {
                error!("Cannot read the settings: {e}");
                system::show_error(&format!("cannot read the settings: {e}"));
                return ExitCode::FAILURE;
            }
        };
        if let Some(e) = tray_error {
            warning!("There is no system tray: {e}");
        }

        if config.host.is_empty() {
            info!("Enter the address of your server and click Connect");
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
                        error!("Cannot read the settings: {e}");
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
                            error!("Stopped because of an error");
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
            tray.remove();
        }
        let _ = link::remove();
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
            info!("Stopped");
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
                error!("Cannot read the settings: {e}");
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
            tray.update(connected, window_open);
        }
    }

    fn show_window(&mut self, token: Option<String>) {
        if self.window_open {
            log::broadcast("focus");
            return;
        }
        system::allow_focus();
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
            Err(e) => error!("Cannot open the window: {e}"),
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

/// Decode an 8-bit RGBA image: its width, its height and the pixels.
pub fn load_icon(data: &'static [u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = png::Decoder::new(io::Cursor::new(data)).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    Some((info.width, info.height, pixels))
}

#[cfg(test)]
mod tests {
    #[test]
    fn icons_load() {
        for data in [
            include_bytes!("../assets/tray.png").as_slice(),
            include_bytes!("../assets/tray_active.png").as_slice(),
        ] {
            let (width, height, pixels) = super::load_icon(data).unwrap();
            assert_eq!(pixels.len(), (width * height * 4) as usize);
        }
    }
}
