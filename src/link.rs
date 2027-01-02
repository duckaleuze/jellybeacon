//! The connection between the background process and others on Linux and Macs, which
//! is a socket.

use std::fs;
use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

use crate::system;

pub type Reader = UnixStream;
pub type Writer = UnixStream;

pub struct Listener(UnixListener);

fn path() -> io::Result<PathBuf> {
    Ok(system::runtime_dir()?.join("jellybeacon.sock"))
}

pub fn connect() -> io::Result<(Reader, Writer)> {
    let stream = UnixStream::connect(path()?)?;
    Ok((stream.try_clone()?, stream))
}

/// Only call this if nobody else is listening.
pub fn listen() -> io::Result<Listener> {
    let path = path()?;
    remove()?;
    let listener = UnixListener::bind(&path)?;
    system::make_private(&path)?;
    Ok(Listener(listener))
}

impl Listener {
    pub fn accept(&self) -> io::Result<(Reader, Writer)> {
        let (stream, _) = self.0.accept()?;
        Ok((stream.try_clone()?, stream))
    }
}

pub fn remove() -> io::Result<()> {
    match fs::remove_file(path()?) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
