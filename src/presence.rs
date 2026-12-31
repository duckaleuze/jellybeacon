//! Turns Jellyfin sessions into Discord activities.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::config::{Config, MusicField, Padding};
use crate::discord::{self, Discord};
use crate::jellyfin::{Item, Jellyfin, Session};
use crate::log::{debug, error, info, verbose, warning};
use crate::metadata::{self, Links, Metadata};
use crate::signal::{Exit, Signal, now};

/// The default Discord application, which provides the name "Jellyfin" and the
/// images below. They are also in `assets/discord`.
const CLIENT_ID: &str = "1588163530899591241";
const DEFAULT_IMAGE: &str = "large_image";
const LOGO_IMAGE: &str = "small_image";
const PAUSED_IMAGE: &str = "media_paused";

const LISTENING: u8 = 2;
const WATCHING: u8 = 3;
/// Which line appears as the status in the member list.
const SHOW_NAME: u8 = 0;
const SHOW_DETAILS: u8 = 2;

const TICKS: f64 = 10_000_000.0;

/// Everything shown for an item that does not change while it plays.
#[derive(Default)]
struct Card {
    /// For the log.
    summary: String,
    listening: bool,
    details: Option<String>,
    state: Option<String>,
    links: Links,
    image: Option<String>,
}

/// Run until stopped, or until it cannot go on.
pub fn run(config: Config, ini_path: &Path, signal: &Arc<Signal>) -> Exit {
    match Worker::start(config, ini_path, signal).and_then(|mut worker| worker.run()) {
        Ok(never) => match never {},
        Err(exit) => exit,
    }
}

enum Never {}

struct Worker<'a> {
    config: Config,
    ini_path: &'a Path,
    signal: &'a Arc<Signal>,
    jellyfin: Jellyfin,
    metadata: Metadata,
    discord: Discord,

    session_id: Option<String>,
    /// The item that `card` is for. The card is missing if it is filtered out.
    item_id: Option<String>,
    card: Option<Card>,
    program: Option<Item>,
    /// Whether an activity is on display.
    shown: bool,
    shown_summary: String,
    shown_paused: bool,
    last_update: f64,
    last_position: Option<f64>,
    last_packet: Option<f64>,
    paused_since: Option<f64>,
    pending: bool,
    warned_missing: bool,
}

impl<'a> Worker<'a> {
    fn start(config: Config, ini_path: &'a Path, signal: &'a Arc<Signal>) -> Result<Self, Exit> {
        let discord = connect_discord(&config, signal)?;
        let mut jellyfin = Jellyfin::new(&config);
        jellyfin.connect(signal, ini_path, config.polling_rate)?;
        let metadata = Metadata::new(&config);
        if metadata.has_tmdb() {
            metadata.check_tmdb();
        } else if config.always_tmdb {
            warning!("Missing TMDB API Key");
        }
        jellyfin.listen(signal, config.polling_rate);
        Ok(Worker {
            config,
            ini_path,
            signal,
            jellyfin,
            metadata,
            discord,
            session_id: None,
            item_id: None,
            card: None,
            program: None,
            shown: false,
            shown_summary: String::new(),
            shown_paused: false,
            last_update: 0.0,
            last_position: None,
            last_packet: None,
            paused_since: None,
            pending: false,
            warned_missing: false,
        })
    }

    fn run(&mut self) -> Result<Never, Exit> {
        loop {
            if self.signal.live().is_some() {
                self.signal.wait_update(self.wait_time())?;
            }
            if let Some((sessions, received)) = self.signal.live() {
                self.update(&sessions, received)?;
                continue;
            }
            match self.jellyfin.sessions() {
                Ok(sessions) => self.update(&sessions, now())?,
                Err(e) => {
                    debug!("Session Error ({e})");
                    let retry = self.config.polling_rate;
                    self.jellyfin.connect(self.signal, self.ini_path, retry)?;
                }
            }
            // Return early if the WebSocket starts to work.
            self.signal.wait_update(self.config.polling_rate)?;
        }
    }

    /// How long nothing needs to be done unless there is news.
    fn wait_time(&self) -> f64 {
        let rate = self.config.polling_rate;
        let since = now() - self.last_update;
        if since < rate && (self.pending || self.shown) {
            return (rate - since).max(0.05);
        }
        match self.last_packet {
            Some(packet) if self.session_id.is_none() && self.shown => {
                let left = packet + self.config.session_timeout - now();
                left.min(rate).max(0.05)
            }
            _ => rate,
        }
    }

    /// Discord allows only a few updates in a given time.
    fn cooling_down(&self) -> bool {
        now() - self.last_update < self.config.polling_rate
    }

    fn update(&mut self, sessions: &[Session], received: f64) -> Result<(), Exit> {
        let session = self.choose(sessions);
        self.session_id = session.and_then(|session| session.id.clone());

        if !self.discord.is_alive() {
            self.reconnect_discord()?;
        }

        let Some((session, item)) = session.and_then(|s| Some((s, s.now_playing_item.as_ref()?)))
        else {
            let expired = self
                .last_packet
                .is_none_or(|packet| now() >= packet + self.config.session_timeout);
            if self.shown && expired {
                self.clear("Activity Cleared", false)?;
            }
            return Ok(());
        };
        let state = session.play_state.as_ref();
        let paused = state.and_then(|s| s.is_paused).unwrap_or(false);
        let position = state.and_then(|s| s.position_ticks);

        let is_channel = item.kind.as_deref() == Some("TvChannel");
        let program_over = is_channel
            && (self.program.as_ref())
                .and_then(|program| timestamp(program.end_date.as_deref()))
                .is_some_and(|end| now() >= end as f64);
        let changed = item.id != self.item_id || program_over;

        if paused {
            let since = *self.paused_since.get_or_insert_with(now);
            if now() - since >= self.config.paused_timeout {
                if self.shown {
                    self.clear("Activity Cleared (Paused Timeout)", true)?;
                }
                return Ok(());
            }
        } else {
            self.paused_since = None;
        }

        if !is_channel {
            self.program = None;
        } else if changed {
            self.program = self.fetch_program(item);
        }

        // When it started, and when it will end.
        let mut start = None;
        let mut end = None;
        let mut current = None;
        if is_channel {
            if let Some(program) = &self.program {
                start = timestamp(program.start_date.as_deref());
                end = timestamp(program.end_date.as_deref());
            }
        } else if let Some(ticks) = position {
            let seconds = ticks as f64 / TICKS;
            current = Some(seconds);
            let started = (received - seconds) as i64;
            start = Some(started);
            end = (item.run_time_ticks)
                .filter(|ticks| *ticks > 0)
                .map(|ticks| (started as f64 + ticks as f64 / TICKS) as i64);
        }
        end = end.filter(|_| !paused);

        if end.is_some_and(|end| now() >= end as f64 + self.config.stale_grace_period) {
            if self.shown {
                self.clear("Activity Cleared (Stale Session)", false)?;
            }
            return Ok(());
        }

        let mut jump = None;
        if !changed
            && !paused
            && !self.shown_paused
            && let (Some(current), Some(position), Some(packet)) =
                (current, self.last_position, self.last_packet)
        {
            let delta = current - (position + received - packet);
            if delta.abs() >= self.config.seek_threshold - 0.5 {
                jump = Some(delta.round());
            }
        }
        let position_found = self.last_position.is_none() && current.is_some() && !paused;
        self.last_position = current;
        self.last_packet = Some(received);

        if changed {
            let permitted = self.permitted(item);
            if permitted != Some(true) {
                self.card = None;
                if self.shown && !self.clear("Activity Cleared", false)? {
                    return Ok(());
                }
                // If it could not be determined, try again next time.
                if permitted.is_some() {
                    self.item_id.clone_from(&item.id);
                }
                return Ok(());
            }
            let Some(card) = self.card(item) else {
                if !self.warned_missing {
                    warning!("Missing Name in Session Data");
                    self.warned_missing = true;
                }
                return Ok(());
            };
            self.warned_missing = false;
            self.card = Some(card);
            self.item_id.clone_from(&item.id);
        }

        let pause_changed = paused != self.shown_paused;
        if changed || position_found || jump.is_some() || pause_changed {
            self.pending = true;
            if pause_changed && self.shown {
                verbose!("PlayState {}", if paused { "Paused" } else { "Resumed" });
            } else if let Some(delta) = jump {
                verbose!("Seek Detected ({delta:+}s)");
            }
        }
        if self.pending && !self.cooling_down() {
            self.pending = false;
            if let Some(card) = &self.card {
                let summary = card.summary.clone();
                let activity = self.activity(card, start, end, paused);
                self.send(activity, summary, paused)?;
            }
        }
        Ok(())
    }

    /// The session to show: preferably one that is playing, of the type with
    /// the highest priority, and the same one as before.
    fn choose<'s>(&self, sessions: &'s [Session]) -> Option<&'s Session> {
        let mut best: Option<(&Session, _)> = None;
        for session in sessions {
            let Some(item) = &session.now_playing_item else {
                continue;
            };
            let has_ids = session.id.as_ref().is_some_and(|id| !id.is_empty())
                && item.id.as_ref().is_some_and(|id| !id.is_empty());
            if !has_ids || session.user_name.as_deref() != Some(&self.jellyfin.username) {
                continue;
            }
            let name = match item.kind.as_deref() {
                Some("Movie") => "Movies",
                Some("Episode") => "Shows",
                Some("Audio") => "Music",
                Some("TvChannel") => "LiveTV",
                _ => continue,
            };
            let types = &self.config.media_types;
            let Some(place) = types.iter().rposition(|t| t == name) else {
                continue;
            };
            let paused = session.play_state.as_ref().and_then(|s| s.is_paused);
            let rank = (
                !paused.unwrap_or(false),
                types.len() - place,
                session.id == self.session_id,
                session.last_activity_date.as_deref().unwrap_or(""),
            );
            if best.as_ref().is_none_or(|(_, other)| rank > *other) {
                best = Some((session, rank));
            }
        }
        best.map(|(session, _)| session)
    }

    fn fetch_program(&self, channel: &Item) -> Option<Item> {
        let id = channel.id.as_deref()?;
        match self.jellyfin.get::<Item>(&format!("/Items/{id}")) {
            Ok(channel) => channel.current_program.map(|program| *program),
            Err(e) => {
                error!("Program Retrieval Error ({e})");
                None
            }
        }
    }

    /// Whether the library and tag filters let an item be shown, if known.
    fn permitted(&self, item: &Item) -> Option<bool> {
        let (libraries, tags) = (&self.config.libraries, &self.config.tags);
        if libraries.items.is_empty() && tags.items.is_empty() {
            return Some(true);
        }
        let id = item.id.as_deref().unwrap_or("");
        let ancestors: Vec<Item> = match self.jellyfin.get(&format!("/Items/{id}/Ancestors")) {
            Ok(ancestors) => ancestors,
            Err(e) => {
                error!("Ancestor Retrieval Error ({e})");
                return None;
            }
        };
        let library = ancestors
            .iter()
            .find(|a| {
                matches!(
                    a.kind.as_deref(),
                    Some("CollectionFolder" | "AggregateFolder")
                )
            })
            .and_then(|a| a.id.as_ref());
        let in_library = library.is_some_and(|id| libraries.items.contains(id));
        let tagged = std::iter::once(item)
            .chain(&ancestors)
            .flat_map(|i| i.tags.iter().flatten())
            .any(|tag| {
                let tag = tag.to_lowercase();
                tags.items.iter().any(|wanted| wanted.to_lowercase() == tag)
            });
        Some(libraries.permits(in_library) && tags.permits(tagged))
    }

    /// Describe an item. Fails if it has no name.
    fn card(&self, item: &Item) -> Option<Card> {
        let mut card = match item.kind.as_deref()? {
            "Episode" => self.episode(item)?,
            "Movie" => self.movie(item)?,
            "Audio" => self.music(item)?,
            _ => self.channel(item),
        };
        if !card.listening && self.config.padding != Padding::Off {
            card.image = (card.image).map(|url| metadata::pad(&url, self.config.padding));
        }
        Some(card)
    }

    /// An image on the Jellyfin server, if Discord can get it from there.
    fn jellyfin_image(&self, id: Option<&str>) -> Option<String> {
        if !self.jellyfin.host.starts_with("https://") {
            return None;
        }
        let host = &self.jellyfin.host;
        Some(format!("{host}/Items/{}/Images/Primary/0", id?))
    }

    fn details(&self, id: Option<&str>) -> Item {
        let Some(id) = id else {
            return Item::default();
        };
        self.jellyfin
            .get(&format!("/Items/{id}"))
            .unwrap_or_else(|e| {
                debug!("Failed to Fetch Details of {id} ({e})");
                Item::default()
            })
    }

    fn series_poster(&self, id: &str, season: Option<i64>) -> Option<String> {
        if self.config.season_over_series {
            self.metadata.season_poster(id, season)
        } else {
            self.metadata.series_poster(id)
        }
    }

    fn episode(&self, item: &Item) -> Option<Card> {
        let name = item.name.as_deref()?;
        let series_name = item.series_name.as_deref()?;
        let (season, episode) = (item.parent_index_number, item.index_number);
        let (state, summary) = match (season, episode) {
            (Some(s), Some(e)) => (
                format!("S{s}:E{e} \u{2022} {name}"),
                format!("{series_name} S{s}:E{e}"),
            ),
            (None, Some(e)) => (
                format!("E{e} \u{2022} {name}"),
                format!("{series_name} E{e}"),
            ),
            _ => (name.to_owned(), format!("{series_name} \u{2022} {name}")),
        };

        let series_id = item.series_id.as_deref();
        let series = self.details(series_id);
        let details = self.details(item.id.as_deref());
        let has_tmdb = self.metadata.has_tmdb();
        let mut tmdb_id = series.tmdb_id();
        if tmdb_id.is_none() && has_tmdb {
            warning!("No TMDB ID Found. Searching...");
            tmdb_id = (self.metadata).find_series(series_name, series.production_year);
        }

        let mut image = None;
        if !self.config.always_tmdb {
            let season_id = item.season_id.as_deref();
            let id = season_id.filter(|_| self.config.season_over_series);
            image = self.jellyfin_image(id.or(series_id));
        }
        if image.is_none()
            && has_tmdb
            && let Some(id) = &tmdb_id
        {
            image = self.series_poster(id, season);
        }

        let mut imdb_id = None;
        if self.config.imdb_links
            && has_tmdb
            && !metadata::has_imdb(details.urls())
            && let (Some(id), Some(season), Some(episode)) = (&tmdb_id, season, episode)
        {
            imdb_id = self.metadata.episode_imdb_id(id, season, episode);
        }
        let mut links = metadata::series_links(
            series.urls(),
            details.urls(),
            season,
            episode,
            self.config.imdb_links,
            imdb_id.as_deref(),
        );
        if links.0.is_none()
            && let Some(id) = &tmdb_id
        {
            links = tmdb_series_links(id, season, episode);
        }
        Some(Card {
            summary,
            listening: false,
            details: Some(series_name.to_owned()),
            state: Some(state),
            links,
            image,
        })
    }

    fn movie(&self, item: &Item) -> Option<Card> {
        let name = item.name.as_deref()?;
        let genres = item.genres.as_deref().unwrap_or_default();
        let genres = genres[..genres.len().min(3)].join(" \u{2022} ");

        let has_tmdb = self.metadata.has_tmdb();
        let mut tmdb_id = item.tmdb_id();
        if tmdb_id.is_none() && has_tmdb {
            warning!("No TMDB ID Found. Searching...");
            tmdb_id = self.metadata.find_movie(name, item.production_year);
        }
        let mut image = None;
        if !self.config.always_tmdb {
            image = self.jellyfin_image(item.id.as_deref());
        }
        if image.is_none()
            && has_tmdb
            && let Some(id) = &tmdb_id
        {
            image = self.metadata.movie_poster(id);
        }
        let mut links = metadata::movie_links(item.urls(), self.config.imdb_links);
        if links.0.is_none() {
            links.0 = tmdb_id.map(|id| format!("https://www.themoviedb.org/movie/{id}"));
        }
        Some(Card {
            summary: name.to_owned(),
            listening: false,
            details: Some(name.to_owned()),
            state: Some(genres),
            links,
            image,
        })
    }

    fn music(&self, item: &Item) -> Option<Card> {
        let track = item.name.as_deref()?;
        let artists = item.artists.as_deref().unwrap_or_default().join(", ");
        let artists = Some(artists).filter(|a| !a.is_empty());
        let album = item.album.clone().filter(|a| !a.is_empty());
        let join = |parts: &[Option<&str>]| {
            let parts: Vec<&str> = parts.iter().copied().flatten().collect();
            parts.join(" \u{2022} ")
        };
        let summary = join(&[Some(track), artists.as_deref().or(album.as_deref())]);

        let mut group_id = item.provider("MusicBrainzReleaseGroup");
        let mut release_id = item.provider("MusicBrainzAlbum");
        let by_release = self.config.release_over_group;
        let album_id = item.album_id.as_deref();
        if album_id.is_some() && (group_id.is_none() || (by_release && release_id.is_none())) {
            let album = self.details(album_id);
            group_id = group_id.or_else(|| album.provider("MusicBrainzReleaseGroup"));
            if by_release {
                release_id = release_id.or_else(|| album.provider("MusicBrainzAlbum"));
            }
        }
        if group_id.is_none()
            && let Some(release) = &release_id
        {
            group_id = self.metadata.release_group_of(release);
        }
        if group_id.is_none()
            && self.config.search_musicbrainz
            && let (Some(artist), Some(album)) = (&item.album_artist, &album)
        {
            warning!("No MusicBrainz ID Found. Searching...");
            group_id = self.metadata.find_release_group(artist, album);
        }

        let mut image = None;
        if !self.config.always_coverart {
            image = self.jellyfin_image(album_id);
        }
        if image.is_none()
            && let Some(group) = &group_id
        {
            let release = release_id.as_deref().filter(|_| by_release);
            image = self.metadata.album_cover(group, release);
        }

        let link = |kind: &str, id: &str| format!("https://musicbrainz.org/{kind}/{id}");
        let track_link = (item.provider("MusicBrainzTrack")).map(|id| link("track", &id));
        let artist_link = item
            .provider("MusicBrainzArtist")
            .or_else(|| item.provider("MusicBrainzAlbumArtist"))
            .and_then(|ids| {
                let id = ids.split([';', '/']).next().unwrap_or("").trim();
                (!id.is_empty()).then(|| link("artist", id))
            });
        let album_link = match (&release_id, &group_id) {
            (Some(id), _) if by_release => Some(link("release", id)),
            (_, Some(id)) => Some(link("release-group", id)),
            _ => None,
        };

        let track = Some(track);
        let (artist_name, album_name) = (artists.as_deref(), album.as_deref());
        let (details, state, links) = match self.config.music_field {
            MusicField::Artist if artists.is_some() => (
                artist_name,
                join(&[track, album_name]),
                (artist_link, track_link.or(album_link)),
            ),
            MusicField::Album if album.is_some() => (
                album_name,
                join(&[track, artist_name]),
                (album_link, track_link.or(artist_link)),
            ),
            _ => (
                track,
                join(&[artist_name, album_name]),
                (track_link, album_link),
            ),
        };
        Some(Card {
            summary,
            listening: true,
            details: details.map(str::to_owned),
            state: Some(state),
            links,
            image,
        })
    }

    fn channel(&self, item: &Item) -> Card {
        let none = Item::default();
        let program = self.program.as_ref().unwrap_or(&none);
        let (season, episode) = (program.parent_index_number, program.index_number);
        let channel = (item.channel_name.as_deref())
            .filter(|name| !name.is_empty())
            .or(item.name.as_deref())
            .map(clean_title)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Live TV".to_owned());
        let title = (program.name.as_deref())
            .map(clean_title)
            .filter(|name| !name.is_empty());
        let details = title.clone().unwrap_or_else(|| channel.clone());
        let (state, summary) = match (season, episode) {
            (Some(s), Some(e)) => (
                format!("S{s}:E{e} ({channel})"),
                format!("{details} S{s}:E{e}"),
            ),
            _ if title.is_some() => (channel.clone(), format!("{details} ({channel})")),
            _ => ("Live Broadcast".to_owned(), details.clone()),
        };

        let has_tmdb = self.metadata.has_tmdb();
        let is_movie = program.is_movie.unwrap_or(false);
        let mut movie_id = program.tmdb_id();
        let mut series_id = None;
        if !is_movie {
            series_id = movie_id.take();
        }
        if has_tmdb && movie_id.is_none() && series_id.is_none() {
            let name = (program.series_name.as_deref())
                .filter(|name| !name.is_empty())
                .or(program.name.as_deref())
                .map(clean_title)
                .filter(|name| !name.is_empty());
            if let Some(name) = name {
                warning!("No TMDB ID Found. Searching...");
                if !is_movie {
                    series_id = self.metadata.find_series(&name, None);
                }
                if series_id.is_none() {
                    movie_id = self.metadata.find_movie(&name, None);
                }
            }
        }

        let mut image = None;
        if !self.config.always_tmdb {
            let own_image = (program.image_tags.as_ref())
                .is_some_and(|tags| tags.get("Primary").is_some_and(|tag| !tag.is_empty()));
            let program_id = program.id.as_deref().filter(|_| own_image);
            image = self.jellyfin_image(program_id.or(item.id.as_deref()));
        }
        if image.is_none() && has_tmdb {
            image = match (&series_id, &movie_id) {
                (Some(id), _) => self.series_poster(id, season),
                (None, Some(id)) => self.metadata.movie_poster(id),
                (None, None) => None,
            };
        }
        let links = match (&series_id, &movie_id) {
            (Some(id), _) => tmdb_series_links(id, season, episode),
            (None, Some(id)) => (Some(format!("https://www.themoviedb.org/movie/{id}")), None),
            (None, None) => (None, None),
        };
        Card {
            summary,
            listening: false,
            details: Some(details),
            state: Some(state),
            links,
            image,
        }
    }

    fn activity(&self, card: &Card, start: Option<i64>, end: Option<i64>, paused: bool) -> Value {
        fn put(map: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
            if let Some(value) = value {
                map.insert(key.to_owned(), value.into());
            }
        }
        let name = self.jellyfin.server_name.as_ref().map(|name| {
            if card.listening {
                name.clone()
            } else {
                format!("on {name}")
            }
        });
        let small_image = match (paused, self.config.show_logo) {
            (true, _) => Some(PAUSED_IMAGE),
            (false, true) => Some(LOGO_IMAGE),
            (false, false) => None,
        };

        let mut timestamps = Map::new();
        put(&mut timestamps, "start", start);
        put(&mut timestamps, "end", end);
        let mut assets = Map::new();
        let image = card.image.as_deref().unwrap_or(DEFAULT_IMAGE);
        put(&mut assets, "large_image", Some(image));
        put(&mut assets, "small_image", small_image);

        let mut activity = Map::new();
        let kind = if card.listening { LISTENING } else { WATCHING };
        let display = if self.config.generic_status {
            SHOW_NAME
        } else {
            SHOW_DETAILS
        };
        put(&mut activity, "type", Some(kind));
        put(&mut activity, "status_display_type", Some(display));
        put(&mut activity, "name", name);
        put(&mut activity, "details", fit(card.details.as_deref()));
        put(&mut activity, "details_url", card.links.0.clone());
        put(&mut activity, "state", fit(card.state.as_deref()));
        put(&mut activity, "state_url", card.links.1.clone());
        if !timestamps.is_empty() {
            put(&mut activity, "timestamps", Some(timestamps));
        }
        put(&mut activity, "assets", Some(assets));
        put(&mut activity, "instance", Some(true));
        json!(activity)
    }

    fn send(&mut self, activity: Value, summary: String, paused: bool) -> Result<(), Exit> {
        if self.shown_summary != summary {
            info!("\"{summary}\"");
        }
        match self.discord.set_activity(Some(activity)) {
            Ok(()) => {}
            // It would be refused again, so there is no point in retrying.
            Err(discord::Error::Rejected(e)) => error!("RPC Update Error: {e}"),
            Err(discord::Error::Connection(e)) => {
                error!("RPC Update Error: {e}");
                return self.reconnect_discord();
            }
        }
        self.last_update = now();
        self.shown = true;
        self.shown_summary = summary;
        self.shown_paused = paused;
        Ok(())
    }

    /// Clear the activity, unless it is too early. Returns whether it is gone.
    fn clear(&mut self, message: &str, paused: bool) -> Result<bool, Exit> {
        if self.cooling_down() {
            return Ok(false);
        }
        match self.discord.set_activity(None) {
            Ok(()) => {}
            Err(discord::Error::Rejected(e)) => error!("RPC Clear Error: {e}"),
            Err(discord::Error::Connection(e)) => {
                error!("RPC Clear Error: {e}");
                self.reconnect_discord()?;
                return Ok(false);
            }
        }
        info!("{message}");
        self.shown = false;
        self.shown_summary.clear();
        self.shown_paused = paused;
        self.last_position = None;
        self.last_packet = None;
        self.last_update = now();
        self.pending = false;
        if !paused {
            // Whatever plays next is new, even if it is the same item.
            self.paused_since = None;
            self.item_id = None;
            self.card = None;
        }
        Ok(true)
    }

    fn reconnect_discord(&mut self) -> Result<(), Exit> {
        self.discord = connect_discord(&self.config, self.signal)?;
        // Discord drops the activity together with the connection.
        self.shown = false;
        self.shown_summary.clear();
        self.last_update = 0.0;
        self.pending = self.card.is_some();
        Ok(())
    }
}

fn connect_discord(config: &Config, signal: &Signal) -> Result<Discord, Exit> {
    let client_id = config.client_id.as_deref().unwrap_or(CLIENT_ID);
    let mut first = true;
    loop {
        match Discord::connect(client_id) {
            Ok(discord) => {
                info!("Connected to Discord Client");
                return Ok(discord);
            }
            Err(discord::Error::Connection(e) | discord::Error::Rejected(e)) if first => {
                error!("Discord Client Connection Error ({e}). Retrying...");
            }
            Err(_) => {}
        }
        first = false;
        signal.sleep(config.polling_rate)?;
    }
}

fn tmdb_series_links(id: &str, season: Option<i64>, episode: Option<i64>) -> Links {
    let series = format!("https://www.themoviedb.org/tv/{id}");
    let below = season.map(|season| metadata::tmdb_episode(&series, season, episode));
    (Some(series), below)
}

fn timestamp(date: Option<&str>) -> Option<i64> {
    let date: jiff::Timestamp = date?.parse().ok()?;
    Some(date.as_second())
}

/// Make text acceptable to Discord, which wants 2 to 128 characters.
fn fit(text: Option<&str>) -> Option<String> {
    let text = text?.trim();
    match text.chars().count() {
        0 => None,
        1 => Some(format!("{text} ")),
        _ => Some(text.chars().take(128).collect()),
    }
}

/// Remove notes such as "[HD]" and "1080p" from the names of broadcasts.
fn clean_title(title: &str) -> String {
    const NOISE: [&str; 13] = [
        "1080p", "1080i", "720p", "4k", "uhd", "fhd", "hd", "sd", "fps", "60fps", "30fps", "hevc",
        "h264",
    ];
    // Drop anything in brackets, if they are closed.
    let mut text = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '{']) {
        let Some(close) = rest[open..].find([')', ']', '}']) else {
            break;
        };
        text.push_str(&rest[..open]);
        rest = &rest[open + close + 1..];
    }
    text.push_str(rest);

    // Then drop those words, wherever they stand on their own.
    let mut clean = String::new();
    let mut word = String::new();
    for c in text.chars().chain(['\0']) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        let lower = word.to_lowercase();
        if !NOISE.contains(&lower.as_str()) && lower != "x264" {
            clean.push_str(&word);
        }
        word.clear();
        clean.push(c);
    }
    clean.pop();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches([' ', '-', ':', '|']);
    if clean.is_empty() {
        title.to_owned()
    } else {
        clean.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_from_jellyfin() {
        assert_eq!(
            timestamp(Some("2026-01-02T03:04:05.0000000Z")),
            Some(1767323045)
        );
        assert_eq!(
            timestamp(Some("2026-01-02T00:04:05-03:00")),
            Some(1767323045)
        );
        assert_eq!(timestamp(Some("yesterday")), None);
        assert_eq!(timestamp(None), None);
    }

    #[test]
    fn text_fits_discord() {
        assert_eq!(fit(None), None);
        assert_eq!(fit(Some("  ")), None);
        assert_eq!(fit(Some("M")).as_deref(), Some("M "));
        assert_eq!(fit(Some(" Up ")).as_deref(), Some("Up"));
        assert_eq!(fit(Some(&"é".repeat(200))).unwrap().chars().count(), 128);
    }

    #[test]
    fn broadcast_titles() {
        for (title, clean) in [
            ("BBC One [UK] HD", "BBC One"),
            ("News | 1080p 60fps", "News"),
            ("HDTV Channel", "HDTV Channel"),
            ("Sports (Live) - 4K", "Sports"),
            ("Open (bracket", "Open (bracket"),
            ("HD", "HD"),
            ("", ""),
        ] {
            assert_eq!(clean_title(title), clean, "{title}");
        }
    }

    #[test]
    fn jellyfin_dates() {
        assert_eq!(
            timestamp(Some("2026-12-31T09:00:00.0000000Z")),
            Some(1_798_707_600)
        );
        assert_eq!(timestamp(Some("soon")), None);
    }
}
