//! Runs the program against a stand-in for Jellyfin and for Discord.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};

struct Setup {
    discord: Option<JoinHandle<()>>,
    _dir: tempfile::TempDir,
    child: Child,
    sessions: Arc<Mutex<Value>>,
    activities: Receiver<Value>,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // On Windows, the next test needs the name of its pipe.
        if cfg!(windows)
            && let Some(discord) = self.discord.take()
        {
            let _ = discord.join();
        }
    }
}

/// Answer HTTP requests, without WebSocket support.
fn jellyfin(sessions: Arc<Mutex<Value>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let sessions = sessions.clone();
            thread::spawn(move || {
                let mut path = String::new();
                let mut authorized = false;
                let mut length = 0;
                let mut reader = BufReader::new(&stream);
                for line in reader.by_ref().lines().map_while(Result::ok) {
                    if path.is_empty() {
                        path = line.split(' ').nth(1).unwrap_or("").to_owned();
                    }
                    authorized |= line.contains("Token=\"secret\"");
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                // Closing a connection with unread data can discard the answer.
                let _ = reader.read_exact(&mut vec![0; length]);
                let body = match path.split('?').next().unwrap() {
                    "/QuickConnect/Initiate" => Some(json!({ "Secret": "s3", "Code": "123456" })),
                    "/QuickConnect/Connect" if path.ends_with("?secret=s3") => {
                        Some(json!({ "Authenticated": true }))
                    }
                    "/Users/AuthenticateWithQuickConnect" => Some(json!({
                        "AccessToken": "secret",
                        "User": { "Name": "duck", "Id": "u1" }
                    })),
                    _ if !authorized => None,
                    "/Users" => Some(json!([{ "Name": "duck", "Id": "u1" }])),
                    "/Sessions" => Some(sessions.lock().unwrap().clone()),
                    "/Items/s1" => Some(json!({
                        "Id": "s1",
                        "ProviderIds": { "Tmdb": "1396" },
                        "ExternalUrls": null
                    })),
                    "/Items/e1" => Some(json!({ "Id": "e1" })),
                    _ => None,
                };
                let status = match body {
                    Some(_) => "200 OK",
                    None if !authorized => "401 Unauthorized",
                    None => "404 Not Found",
                };
                let body = body.unwrap_or(Value::Null).to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    port
}

#[cfg(unix)]
fn listen(dir: &Path) -> impl FnOnce() -> std::os::unix::net::UnixStream + use<> {
    let path = dir.join("discord-ipc-0");
    let listener = std::os::unix::net::UnixListener::bind(path).unwrap();
    move || listener.accept().unwrap().0
}

#[cfg(windows)]
fn listen(_: &Path) -> impl FnOnce() -> Box<dyn ReadWrite> + use<> {
    use interprocess::os::windows::named_pipe::{PipeListenerOptions, PipeMode, pipe_mode};
    let listener = PipeListenerOptions::new()
        .path(r"\\.\pipe\discord-ipc-0")
        .mode(PipeMode::Bytes)
        .create_duplex::<pipe_mode::Bytes>()
        .unwrap();
    move || Box::new(listener.accept().unwrap())
}

#[cfg(windows)]
trait ReadWrite: Read + Write {}
#[cfg(windows)]
impl<T: Read + Write> ReadWrite for T {}

/// Accept activities, and pass them on.
fn discord(dir: &Path) -> (Receiver<Value>, JoinHandle<()>) {
    let (sender, activities) = mpsc::channel();
    let accept = listen(dir);
    let thread = thread::spawn(move || {
        let mut stream = accept();
        let mut header = [0; 8];
        while stream.read_exact(&mut header).is_ok() {
            let len = u32::from_le_bytes(header[4..].try_into().unwrap());
            let mut body = vec![0; len as usize];
            stream.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            if header[0] == 1 {
                let _ = sender.send(body["args"]["activity"].clone());
            }
            let reply = json!({ "evt": null, "nonce": body["nonce"] }).to_string();
            stream.write_all(&1_u32.to_le_bytes()).unwrap();
            let len = reply.len() as u32;
            stream.write_all(&len.to_le_bytes()).unwrap();
            stream.write_all(reply.as_bytes()).unwrap();
        }
    });
    (activities, thread)
}

fn start(login: &str) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Arc::new(Mutex::new(json!([])));
    let port = jellyfin(sessions.clone());
    let (activities, discord) = discord(dir.path());
    let ini = dir.path().join("test.ini");
    let text = format!(
        "[DEFAULT]\njellyfin_host = http://127.0.0.1:{port}/\n{login}\npolling_rate = 1\nsearch_musicbrainz = no\n"
    );
    std::fs::write(&ini, text).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_jellybeacon"))
        .arg("--headless")
        .arg("-i")
        .arg(&ini)
        .arg("-l")
        .arg(dir.path().join("test.log"))
        .env("XDG_RUNTIME_DIR", dir.path())
        .env("NO_PROXY", "*")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    Setup {
        discord: Some(discord),
        _dir: dir,
        child,
        sessions,
        activities,
    }
}

impl Setup {
    fn play(&self, sessions: Value) -> Value {
        *self.sessions.lock().unwrap() = sessions;
        self.activities
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|e| {
                let log = std::fs::read_to_string(self._dir.path().join("test.log"));
                panic!("no activity ({e}), log:\n{}", log.unwrap_or_default())
            })
    }
}

const LOGIN: &str = "jellyfin_api_key = secret\njellyfin_username = duck";

fn episode(user: &str, paused: bool) -> Value {
    json!({
        "Id": "1",
        "UserName": user,
        "PlayState": { "IsPaused": paused, "PositionTicks": 600_000_000_i64 },
        "NowPlayingItem": {
            "Id": "e1",
            "Type": "Episode",
            "Name": "Pilot",
            "SeriesName": "Breaking Bad",
            "SeriesId": "s1",
            "ParentIndexNumber": 1,
            "IndexNumber": 2,
            "RunTimeTicks": 30_000_000_000_i64
        }
    })
}

#[test]
fn shows_pauses_and_clears() {
    let setup = start(LOGIN);
    let shown = setup.play(json!([
        episode("someone else", false),
        episode("duck", false)
    ]));
    assert_eq!(shown["type"], 3);
    assert_eq!(shown["details"], "Breaking Bad");
    assert_eq!(shown["state"], "S1:E2 \u{2022} Pilot");
    assert_eq!(shown["details_url"], "https://www.themoviedb.org/tv/1396");
    assert_eq!(
        shown["state_url"],
        "https://www.themoviedb.org/tv/1396/season/1/episode/2"
    );
    assert_eq!(shown["assets"]["large_image"], "large_image");
    assert_eq!(shown["assets"]["small_image"], "small_image");
    let times = &shown["timestamps"];
    let length = times["end"].as_i64().unwrap() - times["start"].as_i64().unwrap();
    assert_eq!(length, 3000);

    let paused = setup.play(json!([episode("duck", true)]));
    assert_eq!(paused["assets"]["small_image"], "media_paused");
    assert!(paused["timestamps"].get("end").is_none());

    assert_eq!(setup.play(json!([])), Value::Null);
}

#[test]
fn quick_connect_saves_the_login() {
    let setup = start("");
    setup.play(json!([episode("duck", false)]));
    let ini = std::fs::read_to_string(setup._dir.path().join("test.ini")).unwrap();
    assert!(ini.contains("jellyfin_api_key = secret\njellyfin_username = duck\n"));
}

#[test]
fn stops_if_the_key_is_rejected() {
    let mut setup = start("jellyfin_api_key = old\njellyfin_username = duck");
    assert!(!setup.child.wait().unwrap().success());
    let log = std::fs::read_to_string(setup._dir.path().join("test.log")).unwrap();
    assert!(log.contains("rejected the API key"));
}

#[test]
fn keeps_secrets_private() {
    let setup = start(LOGIN);
    setup.play(json!([episode("duck", false)]));
    let dir = setup._dir.path();
    #[cfg(unix)]
    for name in ["test.ini", "test.log"] {
        use std::os::unix::fs::PermissionsExt;
        let mode = dir.join(name).metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
    let log = std::fs::read_to_string(dir.join("test.log")).unwrap();
    assert!(log.contains("Connected to Jellyfin"));
    assert!(!log.contains("secret"));
}
