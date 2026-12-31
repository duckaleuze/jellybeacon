//! Posters, album covers and links from TMDB, MusicBrainz and the Cover Art
//! Archive.

use std::cell::RefCell;
use std::collections::HashMap;
use std::net::IpAddr;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::config::{Config, Padding};
use crate::http::{Error, Http};
use crate::jellyfin::ExternalUrl;
use crate::log::{error, info, verbose, warning};

const TMDB: &str = "https://api.themoviedb.org/3";
const MUSICBRAINZ: &str = "https://musicbrainz.org/ws/2";
const COVER_ART: &str = "https://coverartarchive.org";

/// Results to remember, so that repeats don't need the network.
const MAX_CACHED: usize = 256;

/// Why there is no result.
#[derive(Debug, PartialEq)]
enum Miss {
    NotFound,
    /// The service answered, but had nothing useful.
    Empty,
    Failed,
}

type Found = Result<String, Miss>;

pub struct Metadata {
    http: Http,
    tmdb_key: String,
    /// Two-letter codes; an empty one stands for posters without text.
    languages: Vec<String>,
    cache: RefCell<HashMap<String, String>>,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct Poster {
    file_path: Option<String>,
    iso_639_1: Option<String>,
    vote_average: f64,
    vote_count: i64,
    width: i64,
}

impl Default for Poster {
    fn default() -> Self {
        Poster {
            file_path: None,
            iso_639_1: None,
            vote_average: 0.0,
            vote_count: 0,
            width: 0,
        }
    }
}

impl Metadata {
    pub fn new(config: &Config) -> Metadata {
        let mut languages = Vec::new();
        if config.textless_posters {
            languages.push(String::new());
        }
        for language in &config.tmdb_languages {
            let code = language_code(language).unwrap_or_else(|| language.clone());
            if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
                warning!("Invalid ISO 639-1 Language \"{code}\"");
            }
            languages.push(code);
        }
        Metadata {
            http: Http::new(),
            tmdb_key: config.tmdb_key.clone().unwrap_or_default(),
            languages,
            cache: RefCell::default(),
        }
    }

    pub fn has_tmdb(&self) -> bool {
        !self.tmdb_key.is_empty()
    }

    pub fn check_tmdb(&self) {
        let url = format!("{TMDB}/configuration");
        let query = [("api_key", self.tmdb_key.as_str())];
        match self.http.get::<serde::de::IgnoredAny>(&url, &query, None) {
            Ok(_) => info!("Connected to TMDB API"),
            Err(Error::Status(401)) => warning!("TMDB API Key Rejected (HTTP 401)"),
            Err(Error::Status(429)) => warning!("TMDB API Rate Limit Exceeded (HTTP 429)"),
            Err(e) => error!("TMDB API Error ({e})"),
        }
    }

    /// Fetch something and reduce it to a string, which is then remembered.
    fn lookup<T: DeserializeOwned>(
        &self,
        service: &str,
        url: &str,
        query: &[(&str, &str)],
        pick: impl FnOnce(T) -> Option<String>,
    ) -> Found {
        let mut key = url.to_owned();
        for (name, value) in query {
            key.push_str(&format!("&{name}={value}"));
        }
        if let Some(found) = self.cache.borrow().get(&key) {
            return Ok(found.clone());
        }

        let mut query = query.to_vec();
        if service == "TMDB" {
            query.push(("api_key", &self.tmdb_key));
        }
        match self.http.get(url, &query, None) {
            Ok(data) => {
                let found = pick(data).filter(|s| !s.is_empty()).ok_or(Miss::Empty)?;
                let mut cache = self.cache.borrow_mut();
                if cache.len() >= MAX_CACHED {
                    cache.clear();
                }
                cache.insert(key, found.clone());
                Ok(found)
            }
            Err(Error::Status(404)) => {
                verbose!("Not Found on {service}");
                Err(Miss::NotFound)
            }
            Err(Error::Status(429)) => {
                warning!("{service} Rate Limit Exceeded (HTTP 429)");
                Err(Miss::Failed)
            }
            Err(Error::Parse(e)) => {
                error!("{service} Parsing Error ({e})");
                Err(Miss::Empty)
            }
            Err(e) => {
                error!("{service} Error ({e})");
                Err(Miss::Failed)
            }
        }
    }

    fn search(&self, kind: &str, title: &str, year: Option<(&str, i64)>) -> Option<String> {
        #[derive(Deserialize)]
        struct Results {
            results: Vec<Match>,
        }
        #[derive(Deserialize)]
        struct Match {
            id: i64,
        }
        let url = format!("{TMDB}/search/{kind}");
        let year = year.map(|(name, year)| (name, year.to_string()));
        let mut query = vec![("query", title)];
        if let Some((name, year)) = &year {
            query.push((name, year));
        }
        self.lookup("TMDB", &url, &query, |found: Results| {
            Some(found.results.first()?.id.to_string())
        })
        .ok()
    }

    pub fn find_series(&self, title: &str, year: Option<i64>) -> Option<String> {
        self.search("tv", title, year.map(|y| ("first_air_date_year", y)))
    }

    pub fn find_movie(&self, title: &str, year: Option<i64>) -> Option<String> {
        self.search("movie", title, year.map(|y| ("primary_release_year", y)))
    }

    pub fn episode_imdb_id(&self, series: &str, season: i64, episode: i64) -> Option<String> {
        #[derive(Deserialize)]
        struct Ids {
            imdb_id: Option<String>,
        }
        let url = format!("{TMDB}/tv/{series}/season/{season}/episode/{episode}/external_ids");
        self.lookup("TMDB", &url, &[], |ids: Ids| ids.imdb_id).ok()
    }

    /// The poster of a TMDB item such as "movie/603".
    fn poster(&self, item: &str) -> Found {
        #[derive(Deserialize)]
        struct Images {
            #[serde(default)]
            posters: Vec<Poster>,
        }
        #[derive(Deserialize)]
        struct Details {
            poster_path: Option<String>,
        }
        let image = |path: String| {
            let path = path.trim_start_matches('/');
            (!path.is_empty()).then(|| format!("https://image.tmdb.org/t/p/w500/{path}"))
        };
        let result = if self.languages.is_empty() {
            let url = format!("{TMDB}/{item}");
            self.lookup("TMDB", &url, &[], |d: Details| image(d.poster_path?))
        } else {
            let url = format!("{TMDB}/{item}/images");
            self.lookup("TMDB", &url, &[], |i: Images| {
                image(select_poster(i.posters, &self.languages)?.file_path?)
            })
        };
        if result == Err(Miss::Empty) {
            warning!("No Poster Available on TMDB");
        }
        result
    }

    pub fn movie_poster(&self, id: &str) -> Option<String> {
        self.poster(&format!("movie/{id}")).ok()
    }

    pub fn series_poster(&self, id: &str) -> Option<String> {
        self.poster(&format!("tv/{id}")).ok()
    }

    pub fn season_poster(&self, id: &str, season: Option<i64>) -> Option<String> {
        let Some(season) = season else {
            return self.series_poster(id);
        };
        match self.poster(&format!("tv/{id}/season/{season}")) {
            Err(Miss::NotFound | Miss::Empty) => self.series_poster(id),
            other => other.ok(),
        }
    }

    pub fn find_release_group(&self, artist: &str, album: &str) -> Option<String> {
        #[derive(Deserialize)]
        struct Results {
            #[serde(rename = "release-groups")]
            groups: Vec<Id>,
        }
        let (artist, album) = (lucene(artist), lucene(album));
        let query = format!(
            "(artist:({artist}) OR artistalias:({artist})) AND (releasegroup:({album}) OR alias:({album}))"
        );
        let url = format!("{MUSICBRAINZ}/release-group");
        let query = [("query", query.as_str()), ("fmt", "json")];
        self.lookup("MusicBrainz", &url, &query, |mut found: Results| {
            (!found.groups.is_empty()).then(|| found.groups.swap_remove(0).id)
        })
        .ok()
    }

    pub fn release_group_of(&self, release: &str) -> Option<String> {
        #[derive(Deserialize)]
        struct Release {
            #[serde(rename = "release-group")]
            group: Option<Id>,
        }
        let url = format!("{MUSICBRAINZ}/release/{release}");
        let query = [("inc", "release-groups"), ("fmt", "json")];
        self.lookup("MusicBrainz", &url, &query, |r: Release| Some(r.group?.id))
            .ok()
    }

    fn cover(&self, item: &str) -> Found {
        #[derive(Deserialize)]
        struct Images {
            #[serde(default)]
            images: Vec<Image>,
        }
        #[derive(Deserialize)]
        struct Image {
            image: Option<String>,
        }
        let url = format!("{COVER_ART}/{item}");
        self.lookup("Cover Art Archive", &url, &[], |mut found: Images| {
            (!found.images.is_empty()).then(|| found.images.swap_remove(0).image)?
        })
    }

    pub fn album_cover(&self, group: &str, release: Option<&str>) -> Option<String> {
        if let Some(release) = release {
            match self.cover(&format!("release/{release}")) {
                Err(Miss::NotFound | Miss::Empty) => {}
                other => return other.ok(),
            }
        }
        self.cover(&format!("release-group/{group}")).ok()
    }
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

/// Escape text for a MusicBrainz search, whose syntax would otherwise trip
/// over names such as "AC/DC" or "What's Going On?".
fn lucene(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.to_lowercase().chars() {
        if r#"+-&|!(){}[]^"~*?:\/"#.contains(c) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

fn language_code(name: &str) -> Option<String> {
    let name = name.trim();
    isolang::languages()
        .filter(|language| language.to_639_1().is_some())
        .find(|language| {
            language
                .to_639_1()
                .is_some_and(|code| code.eq_ignore_ascii_case(name))
                || language.to_639_3().eq_ignore_ascii_case(name)
                || language.to_name().eq_ignore_ascii_case(name)
        })
        .and_then(|language| language.to_639_1())
        .map(str::to_owned)
}

/// The best poster in the first language that has any, or else the best.
fn select_poster(posters: Vec<Poster>, languages: &[String]) -> Option<Poster> {
    let language = |poster: &Poster| poster.iso_639_1.clone().unwrap_or_default();
    let wanted = languages
        .iter()
        .find(|wanted| posters.iter().any(|poster| language(poster) == **wanted));
    posters
        .into_iter()
        .filter(|poster| wanted.is_none_or(|wanted| language(poster) == *wanted))
        .reduce(|best, poster| {
            let better = poster
                .vote_average
                .total_cmp(&best.vote_average)
                .then(poster.vote_count.cmp(&best.vote_count))
                .then(poster.width.cmp(&best.width))
                .is_gt();
            if better { poster } else { best }
        })
}

/// Pad an image to a square, as Discord would otherwise crop it.
pub fn pad(url: &str, padding: Padding) -> String {
    let options = match padding {
        Padding::Off => return url.to_owned(),
        Padding::Black => "cbg=black",
        Padding::Transparent => "output=png",
    };
    let mut encoded = String::with_capacity(url.len() * 3 / 2);
    for b in url.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
            encoded.push(b.into());
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("https://wsrv.nl/?url={encoded}&w=512&h=512&fit=contain&{options}")
}

/// Whether a link could work for others, and so may be shown.
fn is_public(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    };
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
        return false;
    }
    match host.parse() {
        Ok(IpAddr::V4(ip)) => {
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.octets()[0] >= 240)
        }
        Ok(IpAddr::V6(ip)) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local())
        }
        Err(_) => true,
    }
}

/// Links for the title and the line below it.
pub type Links = (Option<String>, Option<String>);

fn public_link(entry: &ExternalUrl) -> Option<(String, &str)> {
    let url = entry.url.as_deref().filter(|url| is_public(url))?;
    Some((entry.name.as_deref().unwrap_or("").to_lowercase(), url))
}

pub fn has_imdb(urls: &[ExternalUrl]) -> bool {
    urls.iter()
        .filter_map(|entry| entry.name.as_deref())
        .any(|name| name.eq_ignore_ascii_case("imdb"))
}

pub fn movie_links(urls: &[ExternalUrl], use_imdb: bool) -> Links {
    let link = urls
        .iter()
        .filter_map(public_link)
        .find(|(name, _)| use_imdb || name != "imdb");
    (link.map(|(_, url)| url.to_owned()), None)
}

pub fn series_links(
    series: &[ExternalUrl],
    episode_urls: &[ExternalUrl],
    season: Option<i64>,
    episode: Option<i64>,
    use_imdb: bool,
    episode_imdb_id: Option<&str>,
) -> Links {
    let Some((name, url)) = series
        .iter()
        .filter_map(public_link)
        .find(|(name, _)| use_imdb || name != "imdb")
    else {
        return (None, None);
    };
    let base = url.trim_end_matches('/');
    let own = episode_urls
        .iter()
        .rev()
        .filter_map(public_link)
        .find(|(other, _)| !name.is_empty() && *other == name);
    let below = match (own, season) {
        (Some((_, url)), _) => Some(url.to_owned()),
        (None, None) => None,
        (None, Some(season)) => match (name.as_str(), episode_imdb_id) {
            ("imdb", Some(id)) => Some(format!("https://www.imdb.com/title/{id}")),
            ("imdb", None) if season > 0 => Some(format!("{base}/episodes?season={season}")),
            ("imdb", None) => Some(format!("{base}/episodes")),
            ("tmdb" | "themoviedb", _) => Some(tmdb_episode(base, season, episode)),
            _ => None,
        },
    };
    (Some(url.to_owned()), below)
}

pub fn tmdb_episode(series: &str, season: i64, episode: Option<i64>) -> String {
    match episode {
        Some(episode) => format!("{series}/season/{season}/episode/{episode}"),
        None => format!("{series}/season/{season}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(entries: &[(&str, &str)]) -> Vec<ExternalUrl> {
        entries
            .iter()
            .map(|(name, url)| ExternalUrl {
                name: Some(name.to_string()),
                url: Some(url.to_string()),
            })
            .collect()
    }

    #[test]
    fn public_addresses() {
        for url in [
            "https://example.com/a",
            "http://8.8.8.8:80",
            "https://u@example.com",
        ] {
            assert!(is_public(url), "{url}");
        }
        for url in [
            "",
            "ftp://example.com",
            "http://localhost:8096",
            "http://127.0.0.1",
            "http://192.168.1.5/x",
            "http://10.0.0.1",
            "http://172.20.0.1",
            "http://169.254.1.1",
            "http://[::1]:80/",
            "http://[fd00::1]/",
            "https://",
        ] {
            assert!(!is_public(url), "{url}");
        }
    }

    #[test]
    fn languages() {
        for name in ["es", "ES", "spa", "Spanish", " spanish "] {
            assert_eq!(language_code(name).as_deref(), Some("es"), "{name}");
        }
        assert_eq!(language_code("Klingonese"), None);
    }

    #[test]
    fn poster_choice() {
        let posters = || {
            let poster = |path: &str, lang: Option<&str>, vote, width| Poster {
                file_path: Some(path.to_owned()),
                iso_639_1: lang.map(str::to_owned),
                vote_average: vote,
                vote_count: 1,
                width,
            };
            vec![
                poster("en", Some("en"), 9.0, 500),
                poster("plain", None, 5.0, 500),
                poster("es1", Some("es"), 6.0, 500),
                poster("es2", Some("es"), 6.0, 900),
            ]
        };
        let choose = |languages: &[&str]| {
            let languages: Vec<_> = languages.iter().map(ToString::to_string).collect();
            select_poster(posters(), &languages)
                .unwrap()
                .file_path
                .unwrap()
        };
        assert_eq!(choose(&["fr", "es"]), "es2");
        assert_eq!(choose(&["", "es"]), "plain");
        assert_eq!(choose(&["fr"]), "en");
        assert!(select_poster(vec![], &[]).is_none());
    }

    #[test]
    fn episode_links() {
        let series = urls(&[
            ("IMDb", "https://www.imdb.com/title/tt1/"),
            ("TheMovieDb", "https://www.themoviedb.org/tv/5"),
        ]);
        let (title, below) = series_links(&series, &[], Some(2), Some(3), false, None);
        assert_eq!(title.unwrap(), "https://www.themoviedb.org/tv/5");
        assert_eq!(
            below.unwrap(),
            "https://www.themoviedb.org/tv/5/season/2/episode/3"
        );
        let (_, below) = series_links(&series, &[], Some(2), Some(3), true, None);
        assert_eq!(
            below.unwrap(),
            "https://www.imdb.com/title/tt1/episodes?season=2"
        );
        let own = urls(&[("imdb", "https://www.imdb.com/title/tt9")]);
        let (_, below) = series_links(&series, &own, Some(2), Some(3), true, None);
        assert_eq!(below.unwrap(), "https://www.imdb.com/title/tt9");
    }

    #[test]
    fn private_links_are_not_shown() {
        let local = urls(&[("Local", "http://192.168.0.2/x")]);
        assert_eq!(movie_links(&local, true), (None, None));
    }

    #[test]
    fn padding() {
        assert_eq!(pad("https://a/b?c", Padding::Off), "https://a/b?c");
        assert_eq!(
            pad("https://a/b?c", Padding::Black),
            "https://wsrv.nl/?url=https%3A%2F%2Fa%2Fb%3Fc&w=512&h=512&fit=contain&cbg=black"
        );
    }

    #[test]
    fn search_syntax_is_escaped() {
        assert_eq!(lucene("AC/DC (Live)"), r"ac\/dc \(live\)");
    }
}
