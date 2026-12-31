//! The Jellyfin server: signing in, and following playback sessions.

use std::collections::HashMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use sha2::{Digest, Sha256};
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, client_tls_with_config};

use crate::config::{Config, Ini};
use crate::http::{Error, Http};
use crate::log::{self, debug, error, info};
use crate::signal::{Exit, Signal};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Session {
    pub id: Option<String>,
    pub user_name: Option<String>,
    pub now_playing_item: Option<Item>,
    pub play_state: Option<PlayState>,
    pub last_activity_date: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PlayState {
    pub is_paused: Option<bool>,
    pub position_ticks: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub id: Option<String>,
    #[serde(rename = "Type")]
    pub kind: Option<String>,
    pub name: Option<String>,
    pub index_number: Option<i64>,
    pub parent_index_number: Option<i64>,
    pub production_year: Option<i64>,
    pub run_time_ticks: Option<i64>,
    pub genres: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub provider_ids: Option<HashMap<String, Option<String>>>,
    pub external_urls: Option<Vec<ExternalUrl>>,
    pub series_name: Option<String>,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub artists: Option<Vec<String>>,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub album_artist: Option<String>,
    pub channel_name: Option<String>,
    pub current_program: Option<Box<Item>>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub is_movie: Option<bool>,
    pub image_tags: Option<HashMap<String, String>>,
}

impl Item {
    /// The ID of this item at a metadata provider such as "Tmdb".
    pub fn provider(&self, name: &str) -> Option<String> {
        let id = self.provider_ids.as_ref()?.get(name)?.clone()?;
        Some(id).filter(|id| !id.is_empty())
    }

    pub fn tmdb_id(&self) -> Option<String> {
        self.provider("Tmdb")
            .or_else(|| self.provider("TheMovieDb"))
    }

    pub fn urls(&self) -> &[ExternalUrl] {
        self.external_urls.as_deref().unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ExternalUrl {
    pub name: Option<String>,
    pub url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct User {
    name: String,
    id: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Library {
    pub name: String,
    pub id: String,
}

/// A stable, anonymous ID, so that Jellyfin sees one device.
fn device_id(config: &Config) -> String {
    if let Some(id) = &config.device_id {
        return id.clone();
    }
    // machine-id(5) asks for it to be hashed instead of used directly.
    let machine = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
    let digest = Sha256::digest(format!("jellybeacon {}", machine.trim()));
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Jellyfin {
    pub http: Http,
    pub host: String,
    pub user_id: String,
    pub username: String,
    pub server_name: Option<String>,
    api_key: String,
    device_id: String,
    show_server_name: bool,
}

impl Jellyfin {
    pub fn new(config: &Config) -> Jellyfin {
        let http = Http::new();
        let mut host = config.host.clone();
        if !host.is_empty() && !host.starts_with("http://") && !host.starts_with("https://") {
            host = find_protocol(&http, &host);
            log::warning!("Missing URL Protocol: {host}");
        }
        Jellyfin {
            http,
            host,
            user_id: String::new(),
            username: config.username.clone(),
            server_name: None,
            api_key: config.api_key.clone(),
            device_id: device_id(config),
            show_server_name: config.show_server_name,
        }
    }

    fn auth(&self) -> String {
        let mut auth = format!(
            "MediaBrowser Client=\"Jellybeacon\", Device=\"Discord RPC\", DeviceId=\"{}\", Version=\"{}\"",
            self.device_id,
            env!("CARGO_PKG_VERSION")
        );
        if !self.api_key.is_empty() {
            auth.push_str(&format!(", Token=\"{}\"", self.api_key));
        }
        auth
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        let query: &[(&str, &str)] = match self.user_id.as_str() {
            "" => &[],
            id => &[("userId", id)],
        };
        let url = format!("{}{path}", self.host);
        self.http.get(&url, query, Some(&self.auth()))
    }

    pub fn sessions(&self) -> Result<Vec<Session>, Error> {
        let url = format!("{}/Sessions", self.host);
        self.http.get(&url, &[], Some(&self.auth()))
    }

    pub fn libraries(&mut self) -> Result<Vec<Library>, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Views {
            items: Vec<Library>,
        }
        self.find_user()?;
        if self.user_id.is_empty() {
            return Err(Error::Parse(format!("User Not Found: {}", self.username)));
        }
        let views: Views = self.get(&format!("/Users/{}/Views", self.user_id))?;
        Ok(views.items)
    }

    fn find_user(&mut self) -> Result<(), Error> {
        self.user_id.clear();
        let users: Vec<User> = self.get("/Users")?;
        if let Some(user) = users.into_iter().find(|u| u.name == self.username) {
            self.user_id = user.id;
        }
        Ok(())
    }

    /// Sign in, retrying until the server can be reached.
    pub fn connect(&mut self, signal: &Signal, ini_path: &Path, retry: f64) -> Result<(), Exit> {
        if self.host.is_empty() {
            error!("Missing Key in INI Config: JELLYFIN_HOST");
            return Err(Exit::Failed);
        }
        if self.api_key.is_empty() {
            self.quick_connect(signal, ini_path)?;
        } else if self.username.is_empty() {
            error!("Missing Key in INI Config: JELLYFIN_USERNAME");
            return Err(Exit::Failed);
        }

        let mut first = true;
        loop {
            match self.try_connect() {
                Ok(()) if self.user_id.is_empty() => {
                    error!("Jellyfin User Not Found: {}", self.username);
                    return Err(Exit::Failed);
                }
                Ok(()) => {
                    info!("Connected to Jellyfin Server");
                    return Ok(());
                }
                Err(Error::Status(401)) => {
                    error!("Jellyfin API Key Rejected (HTTP 401)");
                    error!("Clear the API Key and Connect to Sign In With Quick Connect");
                    return Err(Exit::Failed);
                }
                Err(e) if first => error!("Jellyfin API Error ({e}). Retrying..."),
                Err(_) => {}
            }
            first = false;
            signal.sleep(retry)?;
        }
    }

    fn try_connect(&mut self) -> Result<(), Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Info {
            server_name: Option<String>,
        }
        self.find_user()?;
        if self.show_server_name {
            let info: Info = self.get("/System/Info")?;
            self.server_name = Some(info.server_name.unwrap_or_else(|| "Jellyfin".to_owned()));
        }
        Ok(())
    }

    fn quick_connect(&mut self, signal: &Signal, ini_path: &Path) -> Result<(), Exit> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Request {
            secret: String,
            code: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Progress {
            authenticated: bool,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Login {
            access_token: String,
            user: User,
        }

        let auth = self.auth();
        let url = format!("{}/QuickConnect/Initiate", self.host);
        let request: Request = self.http.post(&url, &auth, None).map_err(|e| {
            error!("Failed to Initiate Quick Connect ({e})");
            Exit::Failed
        })?;
        info!("Quick Connect Code: {}", request.code);
        info!("{}/web/#/quickconnect", self.host);

        let url = format!("{}/QuickConnect/Connect", self.host);
        loop {
            let query = [("secret", request.secret.as_str())];
            match self.http.get::<Progress>(&url, &query, Some(&auth)) {
                Ok(progress) if progress.authenticated => break,
                Err(Error::Status(404)) => {
                    error!("Quick Connect Code Expired");
                    return Err(Exit::Failed);
                }
                _ => signal.sleep(5.0)?,
            }
        }

        let url = format!("{}/Users/AuthenticateWithQuickConnect", self.host);
        let body = json!({ "Secret": request.secret });
        let login: Login = self.http.post(&url, &auth, Some(body)).map_err(|e| {
            error!("Failed to Retrieve User Access Token ({e})");
            Exit::Failed
        })?;
        self.api_key = login.access_token;
        self.username = login.user.name;

        let saved = Ini::load(ini_path).and_then(|mut ini| {
            ini.set("JELLYFIN_API_KEY", &self.api_key);
            ini.set("JELLYFIN_USERNAME", &self.username);
            ini.save(ini_path)
        });
        if let Err(e) = saved {
            error!("Failed to Save INI Config ({e})");
        }
        info!(
            "Successfully Authenticated via Quick Connect ({})",
            self.username
        );
        log::broadcast("config");
        Ok(())
    }

    /// Follow sessions over a WebSocket in the background, reconnecting as
    /// needed. Until it works, or if it never does, sessions can be polled.
    pub fn listen(&self, signal: &Arc<Signal>, retry: f64) {
        let socket = Socket {
            url: format!(
                "{}/socket?deviceId={}",
                self.host.replacen("http", "ws", 1),
                self.device_id
            ),
            auth: self.auth(),
        };
        let signal = signal.clone();
        std::thread::spawn(move || {
            let mut first = true;
            while !signal.stopped() {
                let result = socket.run(&signal);
                if signal.live().is_some() {
                    first = true;
                }
                signal.disconnected();
                if let Err(e) = result
                    && first
                {
                    debug!("WebSocket Error ({e})");
                    first = false;
                }
                if signal.sleep(retry).is_err() {
                    break;
                }
            }
        });
    }
}

fn find_protocol(http: &Http, host: &str) -> String {
    for protocol in ["https", "http"] {
        let url = format!("{protocol}://{host}");
        if let Some(200 | 401 | 403) = http.status(&format!("{url}/System/Info/Public")) {
            return url;
        }
    }
    format!("http://{host}")
}

struct Socket {
    url: String,
    auth: String,
}

impl Socket {
    fn run(&self, signal: &Signal) -> Result<(), Box<dyn std::error::Error>> {
        const TICK: Duration = Duration::from_secs(5);
        const KEEP_ALIVE: Duration = Duration::from_secs(30);
        const DEAD: Duration = Duration::from_secs(75);

        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Kind {
            message_type: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Update {
            #[serde(default)]
            data: Option<Vec<Session>>,
        }

        let mut request = self.url.as_str().into_client_request()?;
        let auth = HeaderValue::from_str(&self.auth)?;
        request.headers_mut().insert("Authorization", auth);
        let host = request.uri().host().ok_or("invalid address")?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let tls = request.uri().scheme_str() == Some("wss");
        let port = request.uri().port_u16();
        let port = port.unwrap_or(if tls { 443 } else { 80 });

        let mut stream = Err("host not found".into());
        for address in (host, port).to_socket_addrs()? {
            stream = TcpStream::connect_timeout(&address, TICK).map_err(|e| e.to_string());
            if stream.is_ok() {
                break;
            }
        }
        let stream = stream?;
        stream.set_read_timeout(Some(TICK))?;
        stream.set_write_timeout(Some(TICK))?;
        stream.set_nodelay(true)?;

        let config = WebSocketConfig::default()
            .read_buffer_size(16 * 1024)
            .write_buffer_size(0);
        let (mut socket, _) = client_tls_with_config(request, stream, Some(config), None)
            // The error can include the request, and so the API key.
            .map_err(|e| match e {
                tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)) => {
                    format!("HTTP {}", response.status().as_u16())
                }
                tungstenite::HandshakeError::Failure(e) => e.to_string(),
                tungstenite::HandshakeError::Interrupted(_) => "timed out".to_owned(),
            })?;

        let start = json!({ "MessageType": "SessionsStart", "Data": "0,1500" });
        socket.send(Message::text(start.to_string()))?;

        let mut last_sent = Instant::now();
        let mut last_heard = Instant::now();
        while !signal.stopped() {
            match socket.read() {
                Ok(message) => {
                    last_heard = Instant::now();
                    if let Message::Text(text) = &message
                        && let Ok(kind) = serde_json::from_str::<Kind>(text)
                        && kind.message_type == "Sessions"
                    {
                        let update: Update = serde_json::from_str(text)?;
                        signal.publish(update.data.unwrap_or_default());
                    }
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e.into()),
            }
            if last_heard.elapsed() > DEAD {
                return Err("the server stopped responding".into());
            }
            if last_sent.elapsed() >= KEEP_ALIVE {
                let keep_alive = json!({ "MessageType": "KeepAlive" });
                socket.send(Message::text(keep_alive.to_string()))?;
                socket.send(Message::Ping(Default::default()))?;
                last_sent = Instant::now();
            }
        }
        let _ = socket.close(None);
        Ok(())
    }
}
