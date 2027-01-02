//! The local connection through which the Discord client accepts activities.

use std::io::{self, Read, Write};

use serde_json::{Value, json};

use crate::pipe::Pipe;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

const MAX_FRAME: usize = 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    /// The connection does not work, or no longer does.
    Connection(String),
    /// Discord refused a request, but the connection is fine.
    Rejected(String),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Connection(e.to_string())
    }
}

pub struct Discord {
    pipe: Pipe,
    nonce: u64,
}

impl Discord {
    pub fn connect(client_id: &str) -> Result<Discord, Error> {
        let pipe =
            Pipe::open()?.ok_or_else(|| Error::Connection("Discord not found".to_owned()))?;
        let mut discord = Discord { pipe, nonce: 0 };
        discord.send(HANDSHAKE, &json!({ "v": 1, "client_id": client_id }))?;
        let (_, reply) = discord.receive()?;
        if reply.get("code").is_some() {
            let message = reply["message"].as_str().unwrap_or("handshake refused");
            return Err(Error::Connection(message.to_owned()));
        }
        Ok(discord)
    }

    fn send(&mut self, op: u32, payload: &Value) -> io::Result<()> {
        let body = payload.to_string();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(body.as_bytes());
        self.pipe.write_all(&frame)
    }

    /// Read a message, answering pings along the way.
    fn receive(&mut self) -> Result<(u32, Value), Error> {
        loop {
            let mut first = [0];
            self.pipe.read_exact(&mut first)?;
            if let Some(message) = self.receive_rest(first[0])? {
                return Ok(message);
            }
        }
    }

    fn receive_rest(&mut self, first: u8) -> Result<Option<(u32, Value)>, Error> {
        let mut header = [first, 0, 0, 0, 0, 0, 0, 0];
        self.pipe.read_exact(&mut header[1..])?;
        let [a, b, c, d, e, f, g, h] = header;
        let op = u32::from_le_bytes([a, b, c, d]);
        let len = u32::from_le_bytes([e, f, g, h]) as usize;
        if len > MAX_FRAME {
            return Err(Error::Connection("invalid reply".to_owned()));
        }
        let mut body = vec![0; len];
        self.pipe.read_exact(&mut body)?;
        let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
        match op {
            PING => {
                self.send(PONG, &body)?;
                Ok(None)
            }
            CLOSE => {
                let message = body["message"].as_str().unwrap_or("connection closed");
                Err(Error::Connection(message.to_owned()))
            }
            _ => Ok(Some((op, body))),
        }
    }

    /// Whether Discord is still there, without waiting for anything.
    pub fn is_alive(&mut self) -> bool {
        loop {
            match self.pipe.poll() {
                Ok(Some(first)) if self.receive_rest(first).is_ok() => {}
                Ok(None) => return true,
                _ => return false,
            }
        }
    }

    /// Set the activity, or clear it with `None`.
    pub fn set_activity(&mut self, activity: Option<Value>) -> Result<(), Error> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        let mut args = json!({ "pid": std::process::id() });
        if let Some(activity) = activity {
            args["activity"] = activity;
        }
        let request = json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce });
        self.send(FRAME, &request)?;
        loop {
            let (_, reply) = self.receive()?;
            if reply["nonce"].as_str() != Some(nonce.as_str()) {
                continue;
            }
            if reply["evt"] == "ERROR" {
                let message = reply["data"]["message"].as_str().unwrap_or("unknown error");
                return Err(Error::Rejected(message.to_owned()));
            }
            return Ok(());
        }
    }
}
