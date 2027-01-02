//! The connection to Discord on Linux and Macs, which is a socket.

use std::env;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);

/// Directories where Discord, or its Flatpak and Snap versions, can have
/// put the socket.
fn directories() -> Vec<PathBuf> {
    let base = env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(env::temp_dir, PathBuf::from);
    [
        "",
        "snap.discord",
        "app/com.discordapp.Discord",
        "app/com.discordapp.DiscordCanary",
        "app/dev.vencord.Vesktop",
        ".flatpak/dev.vencord.Vesktop/xdg-run",
    ]
    .iter()
    .map(|dir| base.join(dir))
    .collect()
}

pub struct Pipe(UnixStream);

impl Pipe {
    /// `None` if Discord is not running.
    pub fn open() -> io::Result<Option<Pipe>> {
        for dir in directories() {
            for n in 0..10 {
                if let Ok(socket) = UnixStream::connect(dir.join(format!("discord-ipc-{n}"))) {
                    socket.set_read_timeout(Some(TIMEOUT))?;
                    socket.set_write_timeout(Some(TIMEOUT))?;
                    return Ok(Some(Pipe(socket)));
                }
            }
        }
        Ok(None)
    }

    /// Read a byte if there is one, without waiting for it. Fails if Discord is gone.
    pub fn poll(&mut self) -> io::Result<Option<u8>> {
        let mut byte = [0];
        self.0.set_nonblocking(true)?;
        let result = self.0.read(&mut byte);
        self.0.set_nonblocking(false)?;
        match result {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(_) => Ok(Some(byte[0])),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Pipe {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
