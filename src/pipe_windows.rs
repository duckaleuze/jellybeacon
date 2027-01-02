//! The connection to Discord on Windows, which is a named pipe.
#![allow(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::PeekNamedPipe;

const TIMEOUT: Duration = Duration::from_secs(10);
/// How often to look for an answer while waiting for one.
const INTERVAL: Duration = Duration::from_millis(10);
/// Whoever is at the other end may find out who the user is, but not act as them.
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;

pub struct Pipe(File);

impl Pipe {
    /// `None` if Discord is not running.
    pub fn open() -> io::Result<Option<Pipe>> {
        Ok((0..10).find_map(|n| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(format!(r"\\.\pipe\discord-ipc-{n}"))
                .ok()
                .map(Pipe)
        }))
    }

    /// How much can be read right now. Fails if Discord is gone.
    fn available(&self) -> io::Result<u32> {
        let mut available = 0;
        let pipe = HANDLE(self.0.as_raw_handle());
        // SAFETY: The handle is open, and `available` is valid for writing.
        unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&raw mut available), None) }?;
        Ok(available)
    }

    /// Read a byte if there is one, without waiting for it. Fails if Discord is gone.
    pub fn poll(&mut self) -> io::Result<Option<u8>> {
        if self.available()? == 0 {
            return Ok(None);
        }
        let mut byte = [0];
        self.0.read_exact(&mut byte)?;
        Ok(Some(byte[0]))
    }
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let start = Instant::now();
        while self.available()? == 0 {
            if start.elapsed() > TIMEOUT {
                return Err(ErrorKind::TimedOut.into());
            }
            thread::sleep(INTERVAL);
        }
        self.0.read(buffer)
    }
}

impl Write for Pipe {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
