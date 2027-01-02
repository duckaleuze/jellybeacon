//! The tray icon on Linux.

use std::process::ExitCode;
use std::sync::mpsc::Sender;

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;

use crate::daemon::{Event, load_icon};

pub struct Tray(Handle<Icon>);

/// Show the icon, and run the background process with it.
pub fn run(
    events: Sender<Event>,
    daemon: impl FnOnce(Result<Tray, String>) -> ExitCode,
) -> ExitCode {
    let icon = Icon {
        events,
        connected: false,
        window_open: false,
        icons: [
            icon(include_bytes!("../assets/tray.png")),
            icon(include_bytes!("../assets/tray_active.png")),
        ],
    };
    // The desktop may still be starting up, so don't insist on a tray.
    let handle = icon.assume_sni_available(true).spawn();
    daemon(handle.map(Tray).map_err(|e| e.to_string()))
}

impl Tray {
    pub fn update(&self, connected: bool, window_open: bool) {
        self.0.update(|icon| {
            icon.connected = connected;
            icon.window_open = window_open;
        });
    }

    pub fn remove(&self) {
        self.0.shutdown().wait();
    }
}

struct Icon {
    events: Sender<Event>,
    connected: bool,
    window_open: bool,
    icons: [Option<ksni::Icon>; 2],
}

impl Icon {
    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }
}

impl ksni::Tray for Icon {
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
            "Hide window"
        } else {
            "Show window"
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

/// Trays want ARGB.
fn icon(data: &'static [u8]) -> Option<ksni::Icon> {
    let (width, height, mut pixels) = load_icon(data)?;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    Some(ksni::Icon {
        width: width as i32,
        height: height as i32,
        data: pixels,
    })
}
