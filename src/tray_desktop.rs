//! The icon next to the clock on Windows, and in the menu bar on Macs. Both want it
//! on the main thread, so the background process runs on another one.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::daemon::{Event, load_icon};

enum Change {
    Update { connected: bool, window_open: bool },
    Remove,
    Exit(ExitCode),
}

pub struct Tray(EventLoopProxy<Change>);

impl Tray {
    pub fn update(&self, connected: bool, window_open: bool) {
        let _ = self.0.send_event(Change::Update {
            connected,
            window_open,
        });
    }

    pub fn remove(&self) {
        let _ = self.0.send_event(Change::Remove);
    }
}

/// Show the icon, and run the background process with it.
pub fn run(
    events: Sender<Event>,
    daemon: impl FnOnce(Result<Tray, String>) -> ExitCode + Send + 'static,
) -> ExitCode {
    let mut builder = EventLoop::<Change>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        // It has no windows, so it doesn't belong in the Dock.
        builder
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_activate_ignoring_other_apps(false)
            .with_default_menu(false);
    }
    let event_loop = match builder.build() {
        Ok(event_loop) => event_loop,
        Err(e) => return daemon(Err(e.to_string())),
    };
    let proxy = event_loop.create_proxy();
    let tray = Tray(event_loop.create_proxy());
    thread::spawn(move || {
        let code = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| daemon(Ok(tray))));
        let _ = proxy.send_event(Change::Exit(code.unwrap_or(ExitCode::FAILURE)));
    });
    let mut host = Host {
        events,
        parts: None,
        code: ExitCode::SUCCESS,
    };
    match event_loop.run_app(&mut host) {
        Ok(()) => host.code,
        Err(_) => ExitCode::FAILURE,
    }
}

struct Parts {
    icon: TrayIcon,
    connect: MenuItem,
    window: MenuItem,
    icons: [Option<Icon>; 2],
}

struct Host {
    events: Sender<Event>,
    parts: Option<Parts>,
    code: ExitCode,
}

fn icon(data: &'static [u8]) -> Option<Icon> {
    let (width, height, pixels) = load_icon(data)?;
    Icon::from_rgba(pixels, width, height).ok()
}

impl Parts {
    fn new(events: &Sender<Event>) -> Result<Parts, Box<dyn std::error::Error>> {
        let connect = MenuItem::new("Connect", true, None);
        let window = MenuItem::new("Show window", true, None);
        let quit = MenuItem::new("Quit Jellybeacon", true, None);
        let line = PredefinedMenuItem::separator();
        let menu = Menu::with_items(&[&connect, &window, &line, &quit])?;

        let ids = [&connect, &window, &quit].map(|item| item.id().clone());
        let sender = events.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let _ = match ids.iter().position(|id| *id == event.id) {
                Some(0) => sender.send(Event::Toggle),
                Some(1) => sender.send(Event::ToggleWindow(None)),
                Some(_) => sender.send(Event::Quit),
                None => Ok(()),
            };
        })));
        let sender = events.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let clicked = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            );
            // On a Mac, a click opens the menu, like everywhere in the menu bar.
            if clicked && cfg!(windows) {
                let _ = sender.send(Event::Show(None));
            }
        }));
        let icons = [
            icon(include_bytes!("../assets/tray.png")),
            icon(include_bytes!("../assets/tray_active.png")),
        ];
        let mut builder = TrayIconBuilder::new()
            .with_tooltip("Jellybeacon")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(cfg!(target_os = "macos"));
        if let Some(icon) = icons[0].clone() {
            builder = builder.with_icon(icon);
        }
        Ok(Parts {
            icon: builder.build()?,
            connect,
            window,
            icons,
        })
    }

    fn update(&self, connected: bool, window_open: bool) {
        let _ = self
            .icon
            .set_icon(self.icons[usize::from(connected)].clone());
        self.connect
            .set_text(if connected { "Disconnect" } else { "Connect" });
        self.window.set_text(if window_open {
            "Hide window"
        } else {
            "Show window"
        });
    }
}

impl ApplicationHandler<Change> for Host {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if cause != StartCause::Init {
            return;
        }
        #[cfg(target_os = "macos")]
        reopen::listen(self.events.clone());
        match Parts::new(&self.events) {
            Ok(parts) => self.parts = Some(parts),
            Err(e) => {
                crate::log::warning!("There is no system tray: {e}");
                let _ = self.events.send(Event::Tray(false));
                let _ = self.events.send(Event::Show(None));
            }
        }
    }

    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, change: Change) {
        match change {
            Change::Update {
                connected,
                window_open,
            } => {
                if let Some(parts) = &self.parts {
                    parts.update(connected, window_open);
                }
            }
            Change::Remove => self.parts = None,
            Change::Exit(code) => {
                self.parts = None;
                self.code = code;
                event_loop.exit();
            }
        }
    }
}

/// Opening the app again while it runs. A Mac doesn't start it twice, but tells the
/// one that is running.
#[cfg(target_os = "macos")]
mod reopen {
    #![allow(unsafe_code)]

    use super::{Event, Sender};
    use objc2::rc::Retained;
    use objc2::runtime::NSObject;
    use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};

    define_class!(
        // SAFETY: NSObject has no requirements for subclasses, and there is no Drop.
        #[unsafe(super(NSObject))]
        #[ivars = Sender<Event>]
        struct Listener;

        impl Listener {
            // SAFETY: This is the signature that NSAppleEventManager calls it with.
            #[unsafe(method(reopened:reply:))]
            fn reopened(&self, _: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
                let _ = self.ivars().send(Event::Show(None));
            }
        }
    );

    pub fn listen(events: Sender<Event>) {
        let listener = Listener::alloc().set_ivars(events);
        // SAFETY: This is how NSObjects are made.
        let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: The method exists and has the right signature, and the last two are
        // four characters each.
        unsafe {
            let _: () = msg_send![
                &manager,
                setEventHandler: &*listener,
                andSelector: sel!(reopened:reply:),
                forEventClass: u32::from_be_bytes(*b"aevt"),
                andEventID: u32::from_be_bytes(*b"rapp"),
            ];
        }
        // The manager doesn't keep it alive, and it's needed until the end.
        std::mem::forget(listener);
    }
}
