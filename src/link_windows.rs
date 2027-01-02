//! The connection between the background process and others on Windows, which is a
//! named pipe. Other computers cannot use it, and other users cannot write to it.

use std::io;

use interprocess::os::windows::named_pipe::{
    DuplexPipeStream, PipeListener, PipeListenerOptions, PipeMode, RecvPipeStream, SendPipeStream,
    pipe_mode::Bytes,
};

pub type Reader = RecvPipeStream<Bytes>;
pub type Writer = SendPipeStream<Bytes>;

pub struct Listener(PipeListener<Bytes, Bytes>);

fn path() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\jellybeacon-{user}")
}

pub fn connect() -> io::Result<(Reader, Writer)> {
    Ok(DuplexPipeStream::connect_by_path(path())?.split())
}

/// Only call this if nobody else is listening.
pub fn listen() -> io::Result<Listener> {
    PipeListenerOptions::new()
        .path(path())
        .mode(PipeMode::Bytes)
        .create_duplex()
        .map(Listener)
}

impl Listener {
    pub fn accept(&self) -> io::Result<(Reader, Writer)> {
        Ok(self.0.accept()?.split())
    }
}

/// It is gone once nobody is listening.
pub fn remove() -> io::Result<()> {
    Ok(())
}
