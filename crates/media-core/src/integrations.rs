//! Links to other services the user runs or uses (feature `net`).
//!
//! - **Jellyfin / Emby**: films and shows in the media server are linked to
//!   the discs you own ("Play in Jellyfin"), and the sync report lists
//!   discs not in the library yet, and library titles with no disc recorded.
//! - **OPDS** (Calibre, Calibre-Web, Kavita, Komga and other e-book or comic
//!   servers): books are linked, and can be imported as digital copies.
//! - **Steam**: owned games can be imported as digital copies.
//!
//! Matching uses provider ids first (TMDB, IMDb, ISBN, Steam app id), then
//! a strict title match within the same category. Links are stored in a
//! work's `external_ids` as `<kind>:<integration id>` → the service's id, so
//! they travel with exports and work with any storage backend.

// Parsing and matching are always built; fetching needs the `net` feature.
#![cfg_attr(not(feature = "net"), allow(dead_code, unused_imports))]

use std::collections::BTreeMap;
#[cfg(feature = "net")]
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

#[cfg(feature = "net")]
use crate::client::HttpClient;
use crate::encode;
use crate::model::{Category, CopyInput, Format, Work, WorkInput};
use crate::query::title_key;
use crate::store::{IntegrationConfig, Store, StoreError};

/// Kinds of integration, with labels and what their fields mean.
pub const KINDS: &[KindInfo] = &[
    KindInfo {
        key: "jellyfin",
        label: "Jellyfin",
        url_hint: "Your Jellyfin address, e.g. http://192.168.1.20:8096",
        credential_hint: "An API key from Dashboard → API keys.",
        can_import: false,
    },
    KindInfo {
        key: "emby",
        label: "Emby",
        url_hint: "Your Emby address, e.g. http://192.168.1.20:8096",
        credential_hint: "An API key from Settings → Advanced → API keys.",
        can_import: false,
    },
    KindInfo {
        key: "opds",
        label: "OPDS library (Calibre, Kavita, Komga…)",
        url_hint: "The OPDS catalogue address, e.g. http://nas:8083/opds",
        credential_hint: "username:password if the catalogue needs a login, otherwise leave empty.",
        can_import: true,
    },
    KindInfo {
        key: "steam",
        label: "Steam",
        url_hint: "Leave as https://api.steampowered.com",
        credential_hint: "A Steam Web API key from steamcommunity.com/dev/apikey. Your SteamID64 goes in the next field.",
        can_import: true,
    },
];

#[derive(Clone, Copy, Debug, Serialize)]
pub struct KindInfo {
    pub key: &'static str,
    pub label: &'static str,
    pub url_hint: &'static str,
    pub credential_hint: &'static str,
    /// Whether unmatched titles can be imported as digital copies.
    pub can_import: bool,
}

pub fn kind_info(key: &str) -> Option<&'static KindInfo> {
    KINDS.iter().find(|k| k.key == key)
}

/// A title found in another service.
#[derive(Clone, Debug, Serialize)]
pub struct ExternalTitle {
    pub id: String,
    pub title: String,
    pub year: Option<i64>,
    pub category: Category,
    pub creators: Vec<String>,
    /// e.g. `tmdb`, `imdb`, `isbn`, `steam_app_id`.
    pub provider_ids: BTreeMap<String, String>,
    pub url: Option<String>,
}

/// What a sync did.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SyncReport {
    pub found: usize,
    pub already_linked: usize,
    pub newly_linked: usize,
    pub imported: usize,
    /// In the service, but no matching title in the inventory.
    pub not_in_inventory: Vec<ExternalTitle>,
    /// Owned titles (of the categories this service covers) it does not have.
    pub not_in_service: Vec<(i64, String)>,
}

impl SyncReport {
    pub fn summary(&self) -> String {
        format!(
            "{} found, {} already linked, {} newly linked, {} imported, {} not in your inventory, {} of yours not in the service",
            self.found,
            self.already_linked,
            self.newly_linked,
            self.imported,
            self.not_in_inventory.len(),
            self.not_in_service.len()
        )
    }
}

/// The key under which a work stores its link to this integration.
pub fn link_key(config: &IntegrationConfig) -> String {
    format!("{}:{}", config.kind, config.id)
}

/// Address of a linked title in the service's own web interface.
pub fn link_url(config: &IntegrationConfig, external_id: &str) -> Option<String> {
    let base = config.base_url.trim_end_matches('/');
    match config.kind.as_str() {
        "jellyfin" => Some(format!("{base}/web/#/details?id={}", encode(external_id))),
        "emby" => Some(format!(
            "{base}/web/index.html#!/item?id={}",
            encode(external_id)
        )),
        "steam" => Some(format!(
            "https://store.steampowered.com/app/{}",
            encode(external_id)
        )),
        _ => None,
    }
}

#[cfg(feature = "net")]
fn client() -> HttpClient {
    HttpClient::new(Duration::from_secs(60))
}

#[cfg(feature = "net")]
fn get_json(url: &str, headers: &[(&str, &str)]) -> Result<Value, String> {
    let response = client().send("GET", url, headers, None)?;
    match response.status {
        200..=299 => response.json(),
        401 | 403 => Err("the service refused the API key or login".into()),
        404 => Err("nothing at that address; check the URL".into()),
        status => Err(format!("the service answered {status}")),
    }
}

#[cfg(feature = "net")]
/// Checks the address and credentials, returning a description.
pub fn test_connection(config: &IntegrationConfig) -> Result<String, String> {
    let base = config.base_url.trim_end_matches('/');
    match config.kind.as_str() {
        "jellyfin" | "emby" => {
            let info = get_json(
                &format!("{base}/System/Info"),
                &[("X-Emby-Token", &config.credential)],
            )?;
            Ok(format!(
                "Connected to {} {}",
                info.get("ServerName")
                    .and_then(Value::as_str)
                    .unwrap_or("server"),
                info.get("Version").and_then(Value::as_str).unwrap_or("")
            ))
        }
        "opds" => {
            let titles = fetch(config)?;
            Ok(format!(
                "Connected; the catalogue lists {} titles",
                titles.len()
            ))
        }
        "steam" => {
            let titles = fetch(config)?;
            Ok(format!(
                "Connected; the account owns {} games",
                titles.len()
            ))
        }
        other => Err(format!("unknown integration kind {other:?}")),
    }
}

#[cfg(feature = "net")]
/// Lists everything the service has.
pub fn fetch(config: &IntegrationConfig) -> Result<Vec<ExternalTitle>, String> {
    match config.kind.as_str() {
        "jellyfin" | "emby" => fetch_jellyfin(config),
        "opds" => fetch_opds(config),
        "steam" => fetch_steam(config),
        other => Err(format!("unknown integration kind {other:?}")),
    }
}

#[cfg(feature = "net")]
fn fetch_jellyfin(config: &IntegrationConfig) -> Result<Vec<ExternalTitle>, String> {
    let base = config.base_url.trim_end_matches('/');
    let mut titles = Vec::new();
    let mut start = 0;
    loop {
        let url = format!(
            "{base}/Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds,ProductionYear&StartIndex={start}&Limit=500"
        );
        let page = get_json(&url, &[("X-Emby-Token", &config.credential)])?;
        let items = page
            .get("Items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let total = page
            .get("TotalRecordCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        for item in &items {
            let Some(id) = item.get("Id").and_then(Value::as_str) else {
                continue;
            };
            let mut provider_ids = BTreeMap::new();
            if let Some(ids) = item.get("ProviderIds").and_then(Value::as_object) {
                for (k, v) in ids {
                    if let Some(v) = v.as_str().filter(|v| !v.is_empty()) {
                        provider_ids.insert(k.to_lowercase(), v.to_owned());
                    }
                }
            }
            titles.push(ExternalTitle {
                id: id.to_owned(),
                title: item
                    .get("Name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                year: item.get("ProductionYear").and_then(Value::as_i64),
                category: Category::FilmTv,
                creators: Vec::new(),
                url: link_url(config, id),
                provider_ids,
            });
        }
        start += items.len();
        if items.is_empty() || start >= total {
            return Ok(titles);
        }
    }
}

#[cfg(feature = "net")]
fn fetch_steam(config: &IntegrationConfig) -> Result<Vec<ExternalTitle>, String> {
    let base = if config.base_url.trim().is_empty() {
        "https://api.steampowered.com"
    } else {
        config.base_url.trim_end_matches('/')
    };
    let steam_id = config
        .settings
        .get("steam_id")
        .and_then(Value::as_str)
        .filter(|s| s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty())
        .ok_or("enter your SteamID64 (a 17-digit number)")?;
    let url = format!(
        "{base}/IPlayerService/GetOwnedGames/v1/?key={}&steamid={steam_id}&include_appinfo=1&format=json",
        encode(&config.credential)
    );
    let body = get_json(&url, &[])?;
    let games = body
        .pointer("/response/games")
        .and_then(Value::as_array)
        .ok_or("Steam returned no games; is the profile's game list public?")?;
    Ok(games
        .iter()
        .filter_map(|g| {
            let id = g.get("appid")?.as_u64()?.to_string();
            Some(ExternalTitle {
                title: g.get("name")?.as_str()?.to_owned(),
                year: None,
                category: Category::VideoGame,
                creators: Vec::new(),
                provider_ids: BTreeMap::from([("steam_app_id".to_owned(), id.clone())]),
                url: link_url(config, &id),
                id,
            })
        })
        .collect())
}

#[cfg(feature = "net")]
fn fetch_opds(config: &IntegrationConfig) -> Result<Vec<ExternalTitle>, String> {
    let category = match config.settings.get("category").and_then(Value::as_str) {
        Some("graphic_novel") => Category::GraphicNovel,
        _ => Category::Book,
    };
    let auth = (!config.credential.is_empty())
        .then(|| format!("Basic {}", base64(config.credential.as_bytes())));
    let mut headers = vec![("Accept", "application/atom+xml")];
    if let Some(auth) = &auth {
        headers.push(("Authorization", auth));
    }
    let start = config.base_url.trim().to_owned();
    let mut queue = vec![start.clone()];
    let mut visited = vec![start];
    let mut titles: Vec<ExternalTitle> = Vec::new();
    // Crawl navigation and paginated acquisition feeds, with a limit.
    while let Some(url) = queue.pop() {
        if visited.len() > 300 {
            break;
        }
        let response = client().send("GET", &url, &headers, None)?;
        match response.status {
            200..=299 => {}
            401 | 403 => return Err("the catalogue needs a valid username:password".into()),
            status => return Err(format!("the catalogue answered {status} for {url}")),
        }
        let xml = String::from_utf8_lossy(&response.body);
        let feed = parse_opds(&xml);
        for entry in feed.entries {
            if entry.is_book {
                if !titles.iter().any(|t| t.id == entry.id) {
                    titles.push(ExternalTitle {
                        id: entry.id,
                        title: entry.title,
                        year: entry.year,
                        category,
                        creators: entry.authors,
                        provider_ids: entry
                            .isbn
                            .map(|i| BTreeMap::from([("isbn".into(), i)]))
                            .unwrap_or_default(),
                        url: None,
                    });
                }
            } else {
                for link in entry.subsections {
                    let link = resolve(&url, &link);
                    if !visited.contains(&link) {
                        visited.push(link.clone());
                        queue.push(link);
                    }
                }
            }
        }
        if let Some(next) = feed.next {
            let next = resolve(&url, &next);
            if !visited.contains(&next) {
                visited.push(next.clone());
                queue.push(next);
            }
        }
    }
    Ok(titles)
}

#[derive(Debug, Default)]
struct OpdsFeed {
    entries: Vec<OpdsEntry>,
    next: Option<String>,
}

#[derive(Debug, Default)]
struct OpdsEntry {
    id: String,
    title: String,
    authors: Vec<String>,
    year: Option<i64>,
    isbn: Option<String>,
    is_book: bool,
    subsections: Vec<String>,
}

/// A small, forgiving Atom/OPDS reader: just the elements we need.
fn parse_opds(xml: &str) -> OpdsFeed {
    let mut feed = OpdsFeed::default();
    let (head, body) = xml
        .split_once("<entry")
        .map_or((xml, ""), |(h, _)| (h, &xml[h.len()..]));
    for link in tags(head, "link") {
        if attr(&link, "rel").as_deref() == Some("next") {
            feed.next = attr(&link, "href");
        }
    }
    for entry in body.split("<entry").skip(1) {
        let entry = entry.split("</entry>").next().unwrap_or(entry);
        let mut e = OpdsEntry {
            id: text_of(entry, "id").unwrap_or_default(),
            title: text_of(entry, "title").unwrap_or_default(),
            ..OpdsEntry::default()
        };
        for author in entry.split("<author").skip(1) {
            if let Some(name) = text_of(author, "name") {
                e.authors.push(name);
            }
        }
        e.year = ["dc:issued", "dcterms:issued", "published"]
            .iter()
            .find_map(|t| text_of(entry, t))
            .and_then(|d| d.get(..4).and_then(|y| y.parse().ok()));
        e.isbn = ["dc:identifier", "dcterms:identifier"]
            .iter()
            .find_map(|t| text_of(entry, t))
            .map(|v| v.trim_start_matches("urn:isbn:").to_owned())
            .filter(|v| v.chars().filter(char::is_ascii_digit).count() >= 10);
        for link in tags(entry, "link") {
            let rel = attr(&link, "rel").unwrap_or_default();
            let kind = attr(&link, "type").unwrap_or_default();
            if rel.contains("opds-spec.org/acquisition") {
                e.is_book = true;
            } else if kind.contains("application/atom+xml")
                && !rel.contains("image")
                && let Some(href) = attr(&link, "href")
            {
                e.subsections.push(href);
            }
        }
        if e.id.is_empty() {
            e.id.clone_from(&e.title);
        }
        feed.entries.push(e);
    }
    feed
}

/// Raw `<name …>` start tags.
fn tags(xml: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}");
    xml.match_indices(&open)
        .filter_map(|(i, _)| {
            let rest = &xml[i + open.len()..];
            rest.starts_with([' ', '/', '>', '\n', '\t'])
                .then(|| rest.split('>').next().unwrap_or("").to_owned())
        })
        .collect()
}

fn attr(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!(" {name}={quote}");
        if let Some(i) = tag.find(&needle) {
            let rest = &tag[i + needle.len()..];
            return rest.split(quote).next().map(unescape);
        }
    }
    None
}

fn text_of(xml: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<{name}"))?;
    let rest = &xml[start..];
    let content_start = rest.find('>')? + 1;
    let content = &rest[content_start..];
    let end = content.find(&format!("</{name}>"))?;
    let text = unescape(content[..end].trim());
    let text = text
        .trim_start_matches("<![CDATA[")
        .trim_end_matches("]]>")
        .trim()
        .to_owned();
    (!text.is_empty()).then_some(text)
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Resolves a feed link against the page it was on.
fn resolve(page: &str, href: &str) -> String {
    if href.contains("://") {
        return href.to_owned();
    }
    let origin_end = page.find("://").map_or(0, |i| i + 3);
    let host_end = page[origin_end..]
        .find('/')
        .map_or(page.len(), |i| origin_end + i);
    if href.starts_with('/') {
        format!("{}{href}", &page[..host_end])
    } else {
        let dir_end = page
            .rfind('/')
            .filter(|i| *i >= host_end)
            .unwrap_or(host_end);
        format!("{}/{href}", &page[..dir_end])
    }
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Finds the inventory work an external title belongs to.
fn find_match<'a>(works: &'a [Work], title: &ExternalTitle) -> Option<&'a Work> {
    // Provider ids first.
    for (scheme, value) in &title.provider_ids {
        let hit = works.iter().find(|w| {
            w.external_ids
                .get(scheme)
                .is_some_and(|v| v.eq_ignore_ascii_case(value))
                || (scheme == "isbn"
                    && w.copies
                        .iter()
                        .any(|c| c.identifier.as_deref().map(digits) == Some(digits(value))))
        });
        if hit.is_some() {
            return hit;
        }
    }
    // Then an exact (normalised) title in the same category, with the same
    // year when both are known.
    let key = normalise_title(&title.title);
    let mut candidates = works.iter().filter(|w| {
        w.category == title.category
            && normalise_title(&w.title) == key
            && (w.year.is_none() || title.year.is_none() || w.year == title.year)
    });
    let first = candidates.next()?;
    // Ambiguous titles are left for the person to sort out.
    candidates.next().is_none().then_some(first)
}

fn digits(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase()
}

fn normalise_title(t: &str) -> String {
    crate::search::tokenize(&title_key(t)).join(" ")
}

#[cfg(feature = "net")]
/// Fetches the service's titles, links matching works and optionally
/// imports the rest as digital copies.
pub fn sync(
    store: &mut dyn Store,
    config: &IntegrationConfig,
    import_unmatched: bool,
) -> Result<SyncReport, StoreError> {
    let titles = fetch(config).map_err(StoreError::Backend)?;
    sync_titles(store, config, titles, import_unmatched)
}

/// The matching half of [`sync`], separate for testing.
pub fn sync_titles(
    store: &mut dyn Store,
    config: &IntegrationConfig,
    titles: Vec<ExternalTitle>,
    import_unmatched: bool,
) -> Result<SyncReport, StoreError> {
    let key = link_key(config);
    let mut works = store.list_works()?;
    let mut report = SyncReport {
        found: titles.len(),
        ..SyncReport::default()
    };
    let mut linked_ids: Vec<i64> = Vec::new();
    for title in titles {
        if let Some(work) = works
            .iter()
            .find(|w| w.external_ids.get(&key) == Some(&title.id))
        {
            report.already_linked += 1;
            linked_ids.push(work.id);
            continue;
        }
        if let Some(work) = find_match(&works, &title).cloned() {
            let mut input = WorkInput::from(&work);
            input.external_ids.insert(key.clone(), title.id.clone());
            for (scheme, value) in &title.provider_ids {
                input
                    .external_ids
                    .entry(scheme.clone())
                    .or_insert_with(|| value.clone());
            }
            let updated = store.update_work(work.id, &input, None)?;
            linked_ids.push(updated.id);
            if let Some(slot) = works.iter_mut().find(|w| w.id == updated.id) {
                *slot = updated;
            }
            report.newly_linked += 1;
            continue;
        }
        let can_import = kind_info(&config.kind).is_some_and(|k| k.can_import);
        if import_unmatched && can_import {
            let created = store.create_work(
                &import_input(config, &title, &key),
                &[import_copy(config, &title)],
            )?;
            linked_ids.push(created.id);
            works.push(created);
            report.imported += 1;
        } else {
            report.not_in_inventory.push(title);
        }
    }
    // Owned titles the service does not have (useful for Jellyfin: discs
    // not ripped yet).
    let covered: &[Category] = match config.kind.as_str() {
        "jellyfin" | "emby" => &[Category::FilmTv],
        "steam" => &[],
        _ => &[],
    };
    for work in &works {
        if covered.contains(&work.category) && !linked_ids.contains(&work.id) {
            report.not_in_service.push((work.id, work.display_title()));
        }
    }
    Ok(report)
}

fn import_input(config: &IntegrationConfig, title: &ExternalTitle, key: &str) -> WorkInput {
    let mut external_ids = title.provider_ids.clone();
    external_ids.insert(key.to_owned(), title.id.clone());
    WorkInput {
        category: title.category,
        title: title.title.chars().take(500).collect(),
        year: title.year.filter(|y| (1000..=9999).contains(y)),
        creators: title
            .creators
            .iter()
            .take(50)
            .map(|c| c.chars().take(200).collect())
            .collect(),
        genres: Vec::new(),
        notes: Some(format!("Imported from {}.", config.name)),
        details: serde_json::Map::new(),
        external_ids,
    }
}

fn import_copy(config: &IntegrationConfig, title: &ExternalTitle) -> CopyInput {
    let (format, storefront, platform) = match (config.kind.as_str(), title.category) {
        ("steam", _) => (Format::DigitalGame, Some("steam"), Some("PC (Windows)")),
        (_, Category::GraphicNovel) => (Format::DigitalComic, Some("drm_free"), None),
        _ => (Format::Ebook, Some("drm_free"), None),
    };
    CopyInput {
        format,
        platform: platform.map(str::to_owned),
        storefront: storefront.map(str::to_owned),
        edition: None,
        identifier: title.provider_ids.get("isbn").cloned(),
        condition: None,
        location: Some(config.name.chars().take(200).collect()),
        acquired_on: None,
        notes: None,
        details: serde_json::Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::sqlite::SqliteStore;
    use crate::store::sqlite::tests::{TempDir, copy_input, work_input};

    fn config(kind: &str) -> IntegrationConfig {
        IntegrationConfig {
            id: 3,
            kind: kind.into(),
            name: "Home".into(),
            base_url: "http://jf.local:8096/".into(),
            credential: "k".into(),
            settings: serde_json::Map::new(),
            last_sync_at: None,
            last_sync_status: None,
        }
    }

    fn external(id: &str, title: &str, year: Option<i64>, category: Category) -> ExternalTitle {
        ExternalTitle {
            id: id.into(),
            title: title.into(),
            year,
            category,
            creators: Vec::new(),
            provider_ids: BTreeMap::new(),
            url: None,
        }
    }

    #[test]
    fn links_and_reports_jellyfin_titles() {
        let dir = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        let film = |t: &str, y: &str| work_input(Category::FilmTv, &[("title", t), ("year", y)]);
        let dvd = || copy_input(Category::FilmTv, &[("format", "dvd")]);
        let alien = store.create_work(&film("Alien", "1979"), &[dvd()]).unwrap();
        store
            .create_work(&film("The Thing", "1982"), &[dvd()])
            .unwrap();
        let cfg = config("jellyfin");
        let titles = vec![
            external("a1", "alien", Some(1979), Category::FilmTv),
            external("x9", "Heat", Some(1995), Category::FilmTv),
        ];
        let report = sync_titles(&mut store, &cfg, titles.clone(), true).unwrap();
        assert_eq!(report.newly_linked, 1);
        assert_eq!(report.imported, 0, "Jellyfin titles are never imported");
        assert_eq!(report.not_in_inventory.len(), 1);
        assert_eq!(report.not_in_service.len(), 1);
        assert_eq!(report.not_in_service[0].1, "The Thing");
        let linked = store.get_work(alien.id).unwrap().unwrap();
        assert_eq!(
            linked.external_ids.get("jellyfin:3").map(String::as_str),
            Some("a1")
        );
        assert_eq!(
            link_url(&cfg, "a1").unwrap(),
            "http://jf.local:8096/web/#/details?id=a1"
        );
        let again = sync_titles(&mut store, &cfg, titles, false).unwrap();
        assert_eq!(again.already_linked, 1);
    }

    #[test]
    fn imports_steam_games() {
        let dir = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        let mut steam = external("1145360", "Hades", None, Category::VideoGame);
        steam
            .provider_ids
            .insert("steam_app_id".into(), "1145360".into());
        let report = sync_titles(&mut store, &config("steam"), vec![steam], true).unwrap();
        assert_eq!(report.imported, 1);
        let works = store.list_works().unwrap();
        let copy = &works[0].copies[0];
        assert_eq!(copy.format, Format::DigitalGame);
        assert_eq!(copy.storefront.as_deref(), Some("steam"));
        assert_eq!(
            works[0]
                .external_ids
                .get("steam_app_id")
                .map(String::as_str),
            Some("1145360")
        );
    }

    #[test]
    fn matches_books_by_isbn() {
        let dir = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        store
            .create_work(
                &work_input(Category::Book, &[("title", "Dune (40th anniversary)")]),
                &[copy_input(
                    Category::Book,
                    &[("format", "paperback"), ("identifier", "978-0-441-17271-9")],
                )],
            )
            .unwrap();
        let mut book = external("urn:uuid:1", "Dune", None, Category::Book);
        book.provider_ids
            .insert("isbn".into(), "9780441172719".into());
        let report = sync_titles(&mut store, &config("opds"), vec![book], false).unwrap();
        assert_eq!(report.newly_linked, 1);
    }

    #[test]
    fn parses_opds_feeds() {
        let xml = r#"<?xml version="1.0"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <link rel="next" type="application/atom+xml" href="/opds?page=2"/>
  <entry>
    <title>Dune &amp; More</title>
    <id>urn:uuid:42</id>
    <author><name>Frank Herbert</name></author>
    <dc:issued>1965-08-01</dc:issued>
    <dc:identifier>urn:isbn:9780441172719</dc:identifier>
    <link rel="http://opds-spec.org/acquisition" type="application/epub+zip" href="/get/42"/>
  </entry>
  <entry>
    <title>By author</title>
    <id>nav:authors</id>
    <link rel="subsection" type="application/atom+xml;profile=opds-catalog;kind=navigation" href="authors"/>
  </entry>
</feed>"#;
        let feed = parse_opds(xml);
        assert_eq!(feed.next.as_deref(), Some("/opds?page=2"));
        assert_eq!(feed.entries.len(), 2);
        let book = &feed.entries[0];
        assert!(book.is_book);
        assert_eq!(book.title, "Dune & More");
        assert_eq!(book.authors, ["Frank Herbert"]);
        assert_eq!(book.year, Some(1965));
        assert_eq!(book.isbn.as_deref(), Some("9780441172719"));
        assert_eq!(feed.entries[1].subsections, ["authors"]);
        assert_eq!(
            resolve("http://nas:8083/opds/root", "authors"),
            "http://nas:8083/opds/authors"
        );
        assert_eq!(
            resolve("http://nas:8083/opds", "/x?a=1"),
            "http://nas:8083/x?a=1"
        );
        assert_eq!(base64(b"me:pw"), "bWU6cHc=");
    }
}
