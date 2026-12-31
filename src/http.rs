//! A small JSON client on top of ureq.

use std::fmt;
use std::time::Duration;

use serde::de::DeserializeOwned;
use ureq::Agent;
use ureq::config::RedirectAuthHeaders;
use ureq::http::Response;

const TIMEOUT: Duration = Duration::from_secs(5);
/// The session list includes whole play queues, so it can become large.
const MAX_BODY: u64 = 64 * 1024 * 1024;

pub const USER_AGENT: &str = concat!("Jellybeacon/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub enum Error {
    Status(u16),
    Network(String),
    Parse(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Status(code) => write!(f, "HTTP {code}"),
            Error::Network(e) | Error::Parse(e) => f.write_str(e),
        }
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::Json(e) => Error::Parse(e.to_string()),
            // This one would repeat the URL, which can contain an API key.
            ureq::Error::BadUri(_) => Error::Network("invalid address".to_owned()),
            e => Error::Network(e.to_string()),
        }
    }
}

pub struct Http {
    agent: Agent,
}

impl Http {
    pub fn new() -> Http {
        let agent = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .redirect_auth_headers(RedirectAuthHeaders::SameHost)
            .max_idle_connections(2)
            .max_idle_connections_per_host(1)
            .user_agent(USER_AGENT)
            .build()
            .into();
        Http { agent }
    }

    pub fn get<T: DeserializeOwned>(
        &self,
        url: &str,
        query: &[(&str, &str)],
        auth: Option<&str>,
    ) -> Result<T, Error> {
        let mut request = self.agent.get(url).header("Accept", "application/json");
        for (key, value) in query {
            request = request.query(key, value);
        }
        if let Some(auth) = auth {
            request = request.header("Authorization", auth);
        }
        read(request.call()?)
    }

    pub fn post<T: DeserializeOwned>(
        &self,
        url: &str,
        auth: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, Error> {
        let request = self
            .agent
            .post(url)
            .header("Accept", "application/json")
            .header("Authorization", auth);
        read(match body {
            Some(body) => request.send_json(body)?,
            None => request.send_empty()?,
        })
    }

    pub fn status(&self, url: &str) -> Option<u16> {
        let response = self.agent.get(url).call().ok()?;
        Some(response.status().as_u16())
    }
}

fn read<T: DeserializeOwned>(mut response: Response<ureq::Body>) -> Result<T, Error> {
    if !response.status().is_success() {
        return Err(Error::Status(response.status().as_u16()));
    }
    let body = response.body_mut().with_config().limit(MAX_BODY);
    Ok(body.read_json()?)
}
