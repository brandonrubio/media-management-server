//! SQLite storage: one database file, with photos and covers as files next
//! to it (`photos/`, `covers/`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Map, Value};

use super::{
    ApiToken, IntegrationConfig, NewCover, NewImage, Restored, Result, Scope, Settings, Store,
    StoreError,
};
use crate::model::{
    Category, Copy, CopyInput, Cover, CoverSource, CoverStatus, Format, Photo, Work, WorkInput,
};
use crate::photos;

/// Schema migrations, applied in order. `PRAGMA user_version` records how
/// many have run. Never edit a released migration; append a new one.
const MIGRATIONS: &[&str] = &[
    // 1: the original flat item list.
    r"
CREATE TABLE items (
    id           INTEGER PRIMARY KEY,
    title        TEXT NOT NULL CHECK (length(trim(title)) > 0),
    media_type   TEXT NOT NULL,
    platform     TEXT,
    creator      TEXT,
    release_year INTEGER,
    identifier   TEXT,
    condition    TEXT,
    location     TEXT,
    notes        TEXT,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX items_media_type ON items (media_type);
CREATE INDEX items_platform ON items (platform COLLATE NOCASE);

CREATE TABLE photos (
    id            INTEGER PRIMARY KEY,
    item_id       INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    file_name     TEXT NOT NULL UNIQUE,
    content_type  TEXT NOT NULL,
    original_name TEXT,
    byte_size     INTEGER NOT NULL,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX photos_item_id ON photos (item_id);
",
    // 2: works and copies, per-category details, covers, tokens, integrations.
    // Every old item becomes one work with one copy (same ids).
    r"
CREATE TABLE works (
    id           INTEGER PRIMARY KEY,
    category     TEXT NOT NULL,
    title        TEXT NOT NULL CHECK (length(trim(title)) > 0),
    year         INTEGER,
    creators     TEXT NOT NULL DEFAULT '[]',
    genres       TEXT NOT NULL DEFAULT '[]',
    notes        TEXT,
    details      TEXT NOT NULL DEFAULT '{}',
    external_ids TEXT NOT NULL DEFAULT '{}',
    version      INTEGER NOT NULL DEFAULT 1,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX works_category ON works (category);

CREATE TABLE copies (
    id          INTEGER PRIMARY KEY,
    work_id     INTEGER NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    format      TEXT NOT NULL,
    platform    TEXT,
    storefront  TEXT,
    edition     TEXT,
    identifier  TEXT,
    condition   TEXT,
    location    TEXT,
    acquired_on TEXT,
    notes       TEXT,
    details     TEXT NOT NULL DEFAULT '{}',
    version     INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX copies_work_id ON copies (work_id);

INSERT INTO works (id, category, title, year, creators, notes, created_at, updated_at)
SELECT id,
       CASE media_type
           WHEN 'book' THEN 'book'
           WHEN 'graphic_novel' THEN 'graphic_novel'
           WHEN 'dvd' THEN 'film_tv'
           WHEN 'blu_ray' THEN 'film_tv'
           WHEN 'uhd_blu_ray' THEN 'film_tv'
           WHEN 'video_game' THEN 'video_game'
           ELSE 'other'
       END,
       title, release_year,
       CASE WHEN creator IS NULL THEN '[]' ELSE json_array(creator) END,
       NULL, created_at, updated_at
FROM items;

INSERT INTO copies (id, work_id, format, platform, identifier, condition, location, notes,
                    created_at, updated_at)
SELECT id, id,
       CASE media_type
           WHEN 'book' THEN 'paperback'
           WHEN 'graphic_novel' THEN 'trade_paperback'
           WHEN 'dvd' THEN 'dvd'
           WHEN 'blu_ray' THEN 'blu_ray'
           WHEN 'uhd_blu_ray' THEN 'uhd_blu_ray'
           WHEN 'video_game' THEN
               CASE WHEN lower(coalesce(platform, '')) LIKE '%switch%'
                      OR lower(coalesce(platform, '')) LIKE '%3ds%'
                      OR lower(coalesce(platform, '')) LIKE '%nintendo ds%'
                      OR lower(coalesce(platform, '')) LIKE '%game boy%'
                      OR lower(coalesce(platform, '')) LIKE '%nintendo 64%'
                      OR lower(coalesce(platform, '')) LIKE '%super nintendo%'
                      OR lower(coalesce(platform, '')) LIKE '%snes%'
                      OR lower(coalesce(platform, '')) LIKE '%genesis%'
                      OR lower(coalesce(platform, '')) LIKE '%mega drive%'
                    THEN 'cartridge' ELSE 'disc' END
           ELSE 'other'
       END,
       CASE WHEN media_type = 'video_game' THEN platform END,
       identifier,
       CASE condition
           WHEN 'New / sealed' THEN 'new_sealed'
           WHEN 'Like new' THEN 'like_new'
           WHEN 'Very good' THEN 'very_good'
           WHEN 'Good' THEN 'good'
           WHEN 'Acceptable' THEN 'acceptable'
           WHEN 'Poor' THEN 'poor'
       END,
       location,
       -- Platforms on non-game items, and the free-text notes, end up in the copy's notes.
       CASE
           WHEN media_type <> 'video_game' AND platform IS NOT NULL AND notes IS NOT NULL
               THEN notes || char(10) || 'Platform: ' || platform
           WHEN media_type <> 'video_game' AND platform IS NOT NULL THEN 'Platform: ' || platform
           ELSE notes
       END,
       created_at, updated_at
FROM items;

CREATE TABLE photos_v2 (
    id            INTEGER PRIMARY KEY,
    copy_id       INTEGER NOT NULL REFERENCES copies (id) ON DELETE CASCADE,
    file_name     TEXT NOT NULL UNIQUE,
    content_type  TEXT NOT NULL,
    original_name TEXT,
    alt_text      TEXT,
    byte_size     INTEGER NOT NULL,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO photos_v2 (id, copy_id, file_name, content_type, original_name, byte_size, created_at)
SELECT id, item_id, file_name, content_type, original_name, byte_size, created_at FROM photos;
DROP TABLE photos;
DROP TABLE items;
ALTER TABLE photos_v2 RENAME TO photos;
CREATE INDEX photos_copy_id ON photos (copy_id);

CREATE TABLE covers (
    id              INTEGER PRIMARY KEY,
    work_id         INTEGER NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    file_name       TEXT NOT NULL UNIQUE,
    content_type    TEXT NOT NULL,
    byte_size       INTEGER NOT NULL,
    source          TEXT NOT NULL,
    source_photo_id INTEGER,
    generator       TEXT,
    status          TEXT NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX covers_work_id ON covers (work_id);
CREATE UNIQUE INDEX covers_one_accepted ON covers (work_id) WHERE status = 'accepted';

CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    scope        TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    last_used_at TEXT
);

CREATE TABLE integrations (
    id               INTEGER PRIMARY KEY,
    kind             TEXT NOT NULL,
    name             TEXT NOT NULL,
    base_url         TEXT NOT NULL,
    credential       TEXT NOT NULL DEFAULT '',
    settings         TEXT NOT NULL DEFAULT '{}',
    last_sync_at     TEXT,
    last_sync_status TEXT
);
",
    // 3: TV seasons are recorded per package. A title's season moves onto
    // its copies that do not say what they hold, and "TV season" titles
    // become "TV series".
    r"
UPDATE copies
SET details = json_set(
        details,
        '$.contents', 'season',
        '$.season', (SELECT json_extract(w.details, '$.season') FROM works w WHERE w.id = copies.work_id)
    ),
    version = version + 1
WHERE json_type(details, '$.contents') IS NULL
  AND work_id IN (
    SELECT id FROM works
    WHERE category = 'film_tv' AND json_type(details, '$.season') = 'integer'
  );
UPDATE works
SET details = json_remove(details, '$.season'),
    version = version + 1
WHERE category = 'film_tv' AND json_type(details, '$.season') IS NOT NULL;
UPDATE works
SET details = json_set(details, '$.kind', 'tv_series'),
    version = version + 1
WHERE category = 'film_tv' AND json_extract(details, '$.kind') = 'tv_season';
",
];

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

/// Inventory data in a SQLite database.
pub struct SqliteStore {
    conn: Connection,
    path: PathBuf,
    photos_dir: PathBuf,
    covers_dir: PathBuf,
    /// Every page of the web app starts from the full list of works, so the
    /// last list is kept and reused until the database changes.
    works_cache: Option<WorksCache>,
}

/// The works as of one database state. The state is identified by
/// `PRAGMA data_version`, which changes when another connection (another
/// worker or process) commits, plus this connection's own change counter.
struct WorksCache {
    data_version: i64,
    own_changes: u64,
    works: Vec<Work>,
}

impl SqliteStore {
    /// Opens (creating if needed) the database and brings the schema up to
    /// date. Photos and covers go in folders next to the database.
    pub fn open(path: &Path) -> Result<Self> {
        let files = super::Location::files_dir(path);
        let photos_dir = files.join("photos");
        let covers_dir = files.join("covers");
        for dir in [&files, &photos_dir, &covers_dir] {
            std::fs::create_dir_all(dir).map_err(|e| {
                StoreError::Backend(format!("cannot create {}: {e}", dir.display()))
            })?;
        }
        let mut conn = Connection::open(path)
            .map_err(|e| StoreError::Backend(format!("cannot open {}: {e}", path.display())))?;
        // WAL lets readers proceed while a write is in progress.
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        configure(&conn)?;
        migrate(&mut conn)?;
        Ok(Self {
            conn,
            path: path.to_path_buf(),
            photos_dir,
            covers_dir,
            works_cache: None,
        })
    }

    /// An empty in-memory store with files in `dir` (for tests).
    pub fn open_in_memory(dir: &Path) -> Result<Self> {
        let mut conn = Connection::open_in_memory()?;
        configure(&conn)?;
        migrate(&mut conn)?;
        let photos_dir = dir.join("photos");
        let covers_dir = dir.join("covers");
        std::fs::create_dir_all(&photos_dir)?;
        std::fs::create_dir_all(&covers_dir)?;
        Ok(Self {
            conn,
            path: PathBuf::from(":memory:"),
            photos_dir,
            covers_dir,
            works_cache: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn photos_dir(&self) -> &Path {
        &self.photos_dir
    }

    /// Reads every work with its copies, photos and covers (four queries).
    fn load_works(&self) -> Result<Vec<Work>> {
        let mut copies = self.load_copies(None)?;
        let mut covers = self.load_covers(None)?;
        let mut stmt = self
            .conn
            .prepare_cached(&format!("SELECT {WORK_COLUMNS} FROM works ORDER BY id"))?;
        let works = stmt
            .query_map([], work_from_row)?
            .map(|w| {
                w.map(|mut w| {
                    w.copies = copies.remove(&w.id).unwrap_or_default();
                    w.covers = covers.remove(&w.id).unwrap_or_default();
                    w
                })
            })
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(works)
    }

    fn load_copies(&self, work_ids: Option<i64>) -> Result<HashMap<i64, Vec<Copy>>> {
        let mut photos: HashMap<i64, Vec<Photo>> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT {PHOTO_COLUMNS} FROM photos p JOIN copies c ON c.id = p.copy_id \
                 WHERE (?1 IS NULL OR c.work_id = ?1) ORDER BY p.id"
            ))?;
            for photo in stmt.query_map([work_ids], photo_from_row)? {
                let (photo, _) = photo?;
                photos.entry(photo.copy_id).or_default().push(photo);
            }
        }
        let mut copies: HashMap<i64, Vec<Copy>> = HashMap::new();
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COPY_COLUMNS} FROM copies WHERE (?1 IS NULL OR work_id = ?1) ORDER BY id"
        ))?;
        for copy in stmt.query_map([work_ids], copy_from_row)? {
            let mut copy = copy?;
            copy.photos = photos.remove(&copy.id).unwrap_or_default();
            copies.entry(copy.work_id).or_default().push(copy);
        }
        Ok(copies)
    }

    fn load_covers(&self, work_id: Option<i64>) -> Result<HashMap<i64, Vec<Cover>>> {
        let mut covers: HashMap<i64, Vec<Cover>> = HashMap::new();
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COVER_COLUMNS} FROM covers WHERE (?1 IS NULL OR work_id = ?1) ORDER BY id"
        ))?;
        for cover in stmt.query_map([work_id], cover_from_row)? {
            let (cover, _) = cover?;
            covers.entry(cover.work_id).or_default().push(cover);
        }
        Ok(covers)
    }

    fn insert_copy(conn: &Connection, work_id: i64, copy: &CopyInput) -> Result<i64> {
        conn.prepare_cached(
            "INSERT INTO copies (work_id, format, platform, storefront, edition, identifier, \
             condition, location, notes, details) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?
        .execute(params![
            work_id,
            copy.format.key(),
            copy.platform,
            copy.storefront,
            copy.edition,
            copy.identifier,
            copy.condition,
            copy.location,
            copy.notes,
            json(&copy.details),
        ])?;
        Ok(conn.last_insert_rowid())
    }

    fn work_version(&self, id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT version FROM works WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    fn touch_work(&self, work_id: i64) -> Result<()> {
        self.conn.execute(
            &format!("UPDATE works SET version = version + 1, updated_at = {NOW} WHERE id = ?1"),
            [work_id],
        )?;
        Ok(())
    }

    fn work_of_copy(&self, copy_id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT work_id FROM copies WHERE id = ?1", [copy_id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    fn remove_files(dir: &Path, names: &[String]) {
        for name in names {
            if let Err(err) = photos::remove(dir, name) {
                eprintln!("could not remove file {name}: {err}");
            }
        }
    }

    fn file_names(&self, sql: &str, id: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(sql)?;
        let names = stmt
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(names)
    }

    fn get_cover(&self, id: i64) -> Result<Option<(Cover, String)>> {
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT {COVER_COLUMNS} FROM covers WHERE id = ?1"))?
            .query_row([id], cover_from_row)
            .optional()?)
    }

    fn photo_with_file(&self, id: i64) -> Result<Option<(Photo, String)>> {
        Ok(self
            .conn
            .prepare_cached(&format!(
                "SELECT {PHOTO_COLUMNS} FROM photos p WHERE p.id = ?1"
            ))?
            .query_row([id], photo_from_row)
            .optional()?)
    }

    fn insert_photo(&self, copy_id: i64, image: &NewImage<'_>) -> Result<i64> {
        let name = photos::store(&self.photos_dir, image.data, image.kind)?;
        let result = self
            .conn
            .prepare_cached(
                "INSERT INTO photos (copy_id, file_name, content_type, original_name, alt_text, \
                 byte_size, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, coalesce(?7, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')))",
            )?
            .execute(params![
                copy_id,
                name,
                image.kind.mime_type(),
                image.original_name.filter(|n| !n.is_empty()),
                image.alt_text.filter(|n| !n.trim().is_empty()),
                image.data.len() as i64,
                image.created_at,
            ]);
        match result {
            Ok(_) => Ok(self.conn.last_insert_rowid()),
            Err(err) => {
                Self::remove_files(&self.photos_dir, &[name]);
                Err(err.into())
            }
        }
    }
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

/// Brings the schema up to date.
pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let applied: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(applied.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (index + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

fn json(map: &Map<String, Value>) -> String {
    Value::Object(map.clone()).to_string()
}

fn parse_json<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_default()
}

fn bad_value(column: usize, what: &str, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        format!("unknown {what} {value:?}").into(),
    )
}

const WORK_COLUMNS: &str = "id, category, title, year, creators, genres, notes, details, external_ids, version, created_at, updated_at";

fn work_from_row(row: &Row<'_>) -> rusqlite::Result<Work> {
    let category: String = row.get(1)?;
    Ok(Work {
        id: row.get(0)?,
        category: Category::from_key(&category)
            .ok_or_else(|| bad_value(1, "category", &category))?,
        title: row.get(2)?,
        year: row.get(3)?,
        creators: parse_json(&row.get::<_, String>(4)?),
        genres: parse_json(&row.get::<_, String>(5)?),
        notes: row.get(6)?,
        details: parse_json(&row.get::<_, String>(7)?),
        external_ids: parse_json(&row.get::<_, String>(8)?),
        copies: Vec::new(),
        covers: Vec::new(),
        version: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

const COPY_COLUMNS: &str = "id, work_id, format, platform, storefront, edition, identifier, condition, \
     location, notes, details, version, created_at, updated_at";

fn copy_from_row(row: &Row<'_>) -> rusqlite::Result<Copy> {
    let format: String = row.get(2)?;
    Ok(Copy {
        id: row.get(0)?,
        work_id: row.get(1)?,
        format: Format::from_key(&format).ok_or_else(|| bad_value(2, "format", &format))?,
        platform: row.get(3)?,
        storefront: row.get(4)?,
        edition: row.get(5)?,
        identifier: row.get(6)?,
        condition: row.get(7)?,
        location: row.get(8)?,
        notes: row.get(9)?,
        details: parse_json(&row.get::<_, String>(10)?),
        photos: Vec::new(),
        version: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

const PHOTO_COLUMNS: &str = "p.id, p.copy_id, p.content_type, p.original_name, p.alt_text, p.byte_size, p.created_at, p.file_name";

fn photo_from_row(row: &Row<'_>) -> rusqlite::Result<(Photo, String)> {
    Ok((
        Photo {
            id: row.get(0)?,
            copy_id: row.get(1)?,
            content_type: row.get(2)?,
            original_name: row.get(3)?,
            alt_text: row.get(4)?,
            byte_size: row.get(5)?,
            created_at: row.get(6)?,
        },
        row.get(7)?,
    ))
}

const COVER_COLUMNS: &str = "id, work_id, content_type, byte_size, source, source_photo_id, generator, \
     status, created_at, file_name";

fn cover_from_row(row: &Row<'_>) -> rusqlite::Result<(Cover, String)> {
    let source: String = row.get(4)?;
    let status: String = row.get(7)?;
    Ok((
        Cover {
            id: row.get(0)?,
            work_id: row.get(1)?,
            content_type: row.get(2)?,
            byte_size: row.get(3)?,
            source: CoverSource::from_key(&source)
                .ok_or_else(|| bad_value(4, "cover source", &source))?,
            source_photo_id: row.get(5)?,
            generator: row.get(6)?,
            status: CoverStatus::from_key(&status)
                .ok_or_else(|| bad_value(7, "cover status", &status))?,
            created_at: row.get(8)?,
        },
        row.get(9)?,
    ))
}

impl Store for SqliteStore {
    fn describe(&self) -> String {
        format!("SQLite database {}", self.path.display())
    }

    fn list_works(&mut self) -> Result<Vec<Work>> {
        let data_version: i64 = self
            .conn
            .pragma_query_value(None, "data_version", |row| row.get(0))?;
        let own_changes = self.conn.total_changes();
        if let Some(cache) = &self.works_cache
            && cache.data_version == data_version
            && cache.own_changes == own_changes
        {
            return Ok(cache.works.clone());
        }
        let works = self.load_works()?;
        self.works_cache = Some(WorksCache {
            data_version,
            own_changes,
            works: works.clone(),
        });
        Ok(works)
    }

    fn get_work(&mut self, id: i64) -> Result<Option<Work>> {
        let work = self
            .conn
            .prepare_cached(&format!("SELECT {WORK_COLUMNS} FROM works WHERE id = ?1"))?
            .query_row([id], work_from_row)
            .optional()?;
        let Some(mut work) = work else {
            return Ok(None);
        };
        work.copies = self.load_copies(Some(id))?.remove(&id).unwrap_or_default();
        work.covers = self.load_covers(Some(id))?.remove(&id).unwrap_or_default();
        Ok(Some(work))
    }

    fn create_work(&mut self, work: &WorkInput, copies: &[CopyInput]) -> Result<Work> {
        let tx = self.conn.transaction()?;
        tx.prepare_cached(
            "INSERT INTO works (category, title, year, creators, genres, notes, details, external_ids) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            work.category.key(),
            work.title,
            work.year,
            serde_json::to_string(&work.creators)?,
            serde_json::to_string(&work.genres)?,
            work.notes,
            json(&work.details),
            serde_json::to_string(&work.external_ids)?,
        ])?;
        let id = tx.last_insert_rowid();
        for copy in copies {
            Self::insert_copy(&tx, id, copy)?;
        }
        tx.commit()?;
        self.get_work(id)?.ok_or(StoreError::NotFound)
    }

    fn update_work(&mut self, id: i64, work: &WorkInput, if_version: Option<i64>) -> Result<Work> {
        let current = self.get_work(id)?.ok_or(StoreError::NotFound)?;
        if work.category != current.category
            && current
                .copies
                .iter()
                .any(|c| !work.category.formats().contains(&c.format))
        {
            return Err(StoreError::Invalid(vec![crate::model::FieldError::new(
                "category",
                "The category can only change when every copy's format fits the new category",
            )]));
        }
        let changed = self
            .conn
            .prepare_cached(&format!(
                "UPDATE works SET category = ?2, title = ?3, year = ?4, creators = ?5, genres = ?6, \
                 notes = ?7, details = ?8, external_ids = ?9, version = version + 1, updated_at = {NOW} \
                 WHERE id = ?1 AND (?10 IS NULL OR version = ?10)"
            ))?
            .execute(params![
                id,
                work.category.key(),
                work.title,
                work.year,
                serde_json::to_string(&work.creators)?,
                serde_json::to_string(&work.genres)?,
                work.notes,
                json(&work.details),
                serde_json::to_string(&work.external_ids)?,
                if_version,
            ])?;
        if changed == 0 {
            return Err(StoreError::Conflict {
                current_version: current.version,
            });
        }
        self.get_work(id)?.ok_or(StoreError::NotFound)
    }

    fn delete_work(&mut self, id: i64) -> Result<()> {
        let photos = self.file_names(
            "SELECT p.file_name FROM photos p JOIN copies c ON c.id = p.copy_id WHERE c.work_id = ?1",
            id,
        )?;
        let covers = self.file_names("SELECT file_name FROM covers WHERE work_id = ?1", id)?;
        if self.conn.execute("DELETE FROM works WHERE id = ?1", [id])? == 0 {
            return Err(StoreError::NotFound);
        }
        Self::remove_files(&self.photos_dir, &photos);
        Self::remove_files(&self.covers_dir, &covers);
        Ok(())
    }

    fn get_copy(&mut self, id: i64) -> Result<Option<Copy>> {
        let Some(work_id) = self.work_of_copy(id)? else {
            return Ok(None);
        };
        Ok(self
            .load_copies(Some(work_id))?
            .remove(&work_id)
            .unwrap_or_default()
            .into_iter()
            .find(|c| c.id == id))
    }

    fn add_copy(&mut self, work_id: i64, copy: &CopyInput) -> Result<Copy> {
        if self.work_version(work_id)?.is_none() {
            return Err(StoreError::NotFound);
        }
        let id = Self::insert_copy(&self.conn, work_id, copy)?;
        self.touch_work(work_id)?;
        self.get_copy(id)?.ok_or(StoreError::NotFound)
    }

    fn update_copy(&mut self, id: i64, copy: &CopyInput, if_version: Option<i64>) -> Result<Copy> {
        let current = self.get_copy(id)?.ok_or(StoreError::NotFound)?;
        let changed = self
            .conn
            .prepare_cached(&format!(
                "UPDATE copies SET format = ?2, platform = ?3, storefront = ?4, edition = ?5, \
                 identifier = ?6, condition = ?7, location = ?8, notes = ?9, \
                 details = ?10, version = version + 1, updated_at = {NOW} \
                 WHERE id = ?1 AND (?11 IS NULL OR version = ?11)"
            ))?
            .execute(params![
                id,
                copy.format.key(),
                copy.platform,
                copy.storefront,
                copy.edition,
                copy.identifier,
                copy.condition,
                copy.location,
                copy.notes,
                json(&copy.details),
                if_version,
            ])?;
        if changed == 0 {
            return Err(StoreError::Conflict {
                current_version: current.version,
            });
        }
        self.touch_work(current.work_id)?;
        self.get_copy(id)?.ok_or(StoreError::NotFound)
    }

    fn delete_copy(&mut self, id: i64) -> Result<()> {
        let work_id = self.work_of_copy(id)?.ok_or(StoreError::NotFound)?;
        let photos = self.file_names("SELECT file_name FROM photos WHERE copy_id = ?1", id)?;
        self.conn
            .execute("DELETE FROM copies WHERE id = ?1", [id])?;
        self.touch_work(work_id)?;
        Self::remove_files(&self.photos_dir, &photos);
        Ok(())
    }

    fn add_photo(&mut self, copy_id: i64, image: &NewImage<'_>) -> Result<Photo> {
        let work_id = self.work_of_copy(copy_id)?.ok_or(StoreError::NotFound)?;
        let id = self.insert_photo(copy_id, image)?;
        self.touch_work(work_id)?;
        self.get_photo(id)?.ok_or(StoreError::NotFound)
    }

    fn get_photo(&mut self, id: i64) -> Result<Option<Photo>> {
        Ok(self.photo_with_file(id)?.map(|(p, _)| p))
    }

    fn photo_data(&mut self, id: i64) -> Result<Option<(Photo, Vec<u8>)>> {
        let Some((photo, file)) = self.photo_with_file(id)? else {
            return Ok(None);
        };
        match photos::read(&self.photos_dir, &file) {
            Ok(data) => Ok(Some((photo, data))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn set_photo_alt(&mut self, id: i64, alt_text: Option<&str>) -> Result<Photo> {
        let alt = alt_text.map(str::trim).filter(|a| !a.is_empty());
        if self.conn.execute(
            "UPDATE photos SET alt_text = ?2 WHERE id = ?1",
            params![id, alt],
        )? == 0
        {
            return Err(StoreError::NotFound);
        }
        self.get_photo(id)?.ok_or(StoreError::NotFound)
    }

    fn delete_photo(&mut self, id: i64) -> Result<Photo> {
        let (photo, file) = self.photo_with_file(id)?.ok_or(StoreError::NotFound)?;
        self.conn
            .execute("DELETE FROM photos WHERE id = ?1", [id])?;
        if let Some(work_id) = self.work_of_copy(photo.copy_id)? {
            self.touch_work(work_id)?;
        }
        Self::remove_files(&self.photos_dir, &[file]);
        Ok(photo)
    }

    fn add_cover(&mut self, work_id: i64, image: &NewImage<'_>, cover: &NewCover) -> Result<Cover> {
        if self.work_version(work_id)?.is_none() {
            return Err(StoreError::NotFound);
        }
        let name = photos::store(&self.covers_dir, image.data, image.kind)?;
        let result = (|| -> Result<i64> {
            let tx = self.conn.unchecked_transaction()?;
            if cover.status == CoverStatus::Accepted {
                tx.execute(
                    "UPDATE covers SET status = 'rejected' WHERE work_id = ?1 AND status = 'accepted'",
                    [work_id],
                )?;
            }
            tx.prepare_cached(
                "INSERT INTO covers (work_id, file_name, content_type, byte_size, source, \
                 source_photo_id, generator, status, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, coalesce(?9, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')))",
            )?
            .execute(params![
                work_id,
                name,
                image.kind.mime_type(),
                image.data.len() as i64,
                cover.source.key(),
                cover.source_photo_id,
                cover.generator,
                cover.status.key(),
                image.created_at,
            ])?;
            let id = tx.last_insert_rowid();
            tx.commit()?;
            Ok(id)
        })();
        let id = match result {
            Ok(id) => id,
            Err(err) => {
                Self::remove_files(&self.covers_dir, &[name]);
                return Err(err);
            }
        };
        self.touch_work(work_id)?;
        Ok(self.get_cover(id)?.ok_or(StoreError::NotFound)?.0)
    }

    fn cover_data(&mut self, id: i64) -> Result<Option<(Cover, Vec<u8>)>> {
        let Some((cover, file)) = self.get_cover(id)? else {
            return Ok(None);
        };
        match photos::read(&self.covers_dir, &file) {
            Ok(data) => Ok(Some((cover, data))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn set_cover_status(&mut self, id: i64, status: CoverStatus) -> Result<Cover> {
        let (cover, _) = self.get_cover(id)?.ok_or(StoreError::NotFound)?;
        let tx = self.conn.transaction()?;
        if status == CoverStatus::Accepted {
            tx.execute(
                "UPDATE covers SET status = 'rejected' WHERE work_id = ?1 AND status = 'accepted' AND id <> ?2",
                [cover.work_id, id],
            )?;
        }
        tx.execute(
            "UPDATE covers SET status = ?2 WHERE id = ?1",
            params![id, status.key()],
        )?;
        tx.commit()?;
        self.touch_work(cover.work_id)?;
        Ok(self.get_cover(id)?.ok_or(StoreError::NotFound)?.0)
    }

    fn delete_cover(&mut self, id: i64) -> Result<Cover> {
        let (cover, file) = self.get_cover(id)?.ok_or(StoreError::NotFound)?;
        self.conn
            .execute("DELETE FROM covers WHERE id = ?1", [id])?;
        self.touch_work(cover.work_id)?;
        Self::remove_files(&self.covers_dir, &[file]);
        Ok(cover)
    }

    fn restore_work(&mut self, work: &Work) -> Result<Restored> {
        let tx = self.conn.transaction()?;
        tx.prepare_cached(
            "INSERT INTO works (category, title, year, creators, genres, notes, details, external_ids, \
             version, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, \
             coalesce(nullif(?10, ''), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')), \
             coalesce(nullif(?11, ''), strftime('%Y-%m-%dT%H:%M:%SZ', 'now')))",
        )?
        .execute(params![
            work.category.key(),
            work.title,
            work.year,
            serde_json::to_string(&work.creators)?,
            serde_json::to_string(&work.genres)?,
            work.notes,
            json(&work.details),
            serde_json::to_string(&work.external_ids)?,
            work.version.max(1),
            work.created_at,
            work.updated_at,
        ])?;
        let work_id = tx.last_insert_rowid();
        let mut restored = Restored {
            work_id,
            copies: Vec::new(),
        };
        for copy in &work.copies {
            let id = Self::insert_copy(&tx, work_id, &CopyInput::from(copy))?;
            tx.execute(
                "UPDATE copies SET version = ?2, \
                 created_at = coalesce(nullif(?3, ''), created_at), \
                 updated_at = coalesce(nullif(?4, ''), updated_at) WHERE id = ?1",
                params![id, copy.version.max(1), copy.created_at, copy.updated_at],
            )?;
            restored.copies.push((copy.id, id));
        }
        tx.commit()?;
        Ok(restored)
    }

    fn clear(&mut self) -> Result<()> {
        let photos: Vec<String> = self
            .conn
            .prepare("SELECT file_name FROM photos")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let covers: Vec<String> = self
            .conn
            .prepare("SELECT file_name FROM covers")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        self.conn.execute("DELETE FROM works", [])?;
        Self::remove_files(&self.photos_dir, &photos);
        Self::remove_files(&self.covers_dir, &covers);
        Ok(())
    }
}

fn token_from_row(row: &Row<'_>) -> rusqlite::Result<ApiToken> {
    let scope: String = row.get(2)?;
    Ok(ApiToken {
        id: row.get(0)?,
        name: row.get(1)?,
        scope: Scope::from_key(&scope).ok_or_else(|| bad_value(2, "scope", &scope))?,
        created_at: row.get(3)?,
        last_used_at: row.get(4)?,
    })
}

fn integration_from_row(row: &Row<'_>) -> rusqlite::Result<IntegrationConfig> {
    Ok(IntegrationConfig {
        id: row.get(0)?,
        kind: row.get(1)?,
        name: row.get(2)?,
        base_url: row.get(3)?,
        credential: row.get(4)?,
        settings: parse_json(&row.get::<_, String>(5)?),
        last_sync_at: row.get(6)?,
        last_sync_status: row.get(7)?,
    })
}

const INTEGRATION_COLUMNS: &str =
    "id, kind, name, base_url, credential, settings, last_sync_at, last_sync_status";

impl Settings for SqliteStore {
    fn create_token(&mut self, name: &str, scope: Scope, token_hash: &str) -> Result<ApiToken> {
        self.conn.execute(
            "INSERT INTO api_tokens (name, scope, token_hash) VALUES (?1, ?2, ?3)",
            params![name, scope.key(), token_hash],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(self.conn.query_row(
            "SELECT id, name, scope, created_at, last_used_at FROM api_tokens WHERE id = ?1",
            [id],
            token_from_row,
        )?)
    }

    fn use_token(&mut self, token_hash: &str) -> Result<Option<ApiToken>> {
        let token = self
            .conn
            .prepare_cached(
                "SELECT id, name, scope, created_at, last_used_at FROM api_tokens WHERE token_hash = ?1",
            )?
            .query_row([token_hash], token_from_row)
            .optional()?;
        if let Some(token) = &token {
            // Only record use once a minute, to avoid a write per request.
            self.conn.execute(
                &format!(
                    "UPDATE api_tokens SET last_used_at = {NOW} WHERE id = ?1 AND \
                     (last_used_at IS NULL OR last_used_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 minute'))"
                ),
                [token.id],
            )?;
        }
        Ok(token)
    }

    fn list_tokens(&mut self) -> Result<Vec<ApiToken>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, scope, created_at, last_used_at FROM api_tokens ORDER BY id",
        )?;
        let tokens = stmt
            .query_map([], token_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(tokens)
    }

    fn revoke_token(&mut self, id: i64) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM api_tokens WHERE id = ?1", [id])?
            == 0
        {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    fn list_integrations(&mut self) -> Result<Vec<IntegrationConfig>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {INTEGRATION_COLUMNS} FROM integrations ORDER BY name COLLATE NOCASE, id"
        ))?;
        let list = stmt
            .query_map([], integration_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(list)
    }

    fn get_integration(&mut self, id: i64) -> Result<Option<IntegrationConfig>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {INTEGRATION_COLUMNS} FROM integrations WHERE id = ?1"),
                [id],
                integration_from_row,
            )
            .optional()?)
    }

    fn save_integration(&mut self, c: &IntegrationConfig) -> Result<i64> {
        if c.id == 0 {
            self.conn.execute(
                "INSERT INTO integrations (kind, name, base_url, credential, settings) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![c.kind, c.name, c.base_url, c.credential, json(&c.settings)],
            )?;
            Ok(self.conn.last_insert_rowid())
        } else {
            let changed = self.conn.execute(
                "UPDATE integrations SET kind = ?2, name = ?3, base_url = ?4, credential = ?5, settings = ?6 WHERE id = ?1",
                params![c.id, c.kind, c.name, c.base_url, c.credential, json(&c.settings)],
            )?;
            if changed == 0 {
                return Err(StoreError::NotFound);
            }
            Ok(c.id)
        }
    }

    fn delete_integration(&mut self, id: i64) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM integrations WHERE id = ?1", [id])?
            == 0
        {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }

    fn record_sync(&mut self, id: i64, status: &str) -> Result<()> {
        self.conn.execute(
            &format!(
                "UPDATE integrations SET last_sync_at = {NOW}, last_sync_status = ?2 WHERE id = ?1"
            ),
            params![id, status],
        )?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Draft, validate_copy, validate_work};
    use crate::photos::ImageKind;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "media-core-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn work_input(category: Category, pairs: &[(&str, &str)]) -> WorkInput {
        let draft: Draft = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::from(*v)))
            .collect();
        validate_work(category, &draft, "", false).unwrap()
    }

    pub fn copy_input(category: Category, pairs: &[(&str, &str)]) -> CopyInput {
        let draft: Draft = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::from(*v)))
            .collect();
        validate_copy(category, &draft, "", false).unwrap()
    }

    const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0fake-jpeg";

    #[test]
    fn works_copies_photos_and_covers() {
        let dir = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        let film = work_input(
            Category::FilmTv,
            &[("title", "Blade Runner"), ("year", "1982")],
        );
        let work = store
            .create_work(
                &film,
                &[
                    copy_input(Category::FilmTv, &[("format", "dvd")]),
                    copy_input(
                        Category::FilmTv,
                        &[("format", "uhd_blu_ray"), ("discs", "2")],
                    ),
                ],
            )
            .unwrap();
        assert_eq!(work.formats(), [Format::Dvd, Format::UhdBluRay]);
        assert_eq!(work.copies[1].value("discs"), Some(2.into()));

        // Optimistic concurrency.
        let v = work.version;
        let renamed = WorkInput {
            title: "Blade Runner (Final Cut)".into(),
            ..film.clone()
        };
        let updated = store.update_work(work.id, &renamed, Some(v)).unwrap();
        assert_eq!(updated.version, v + 1);
        assert!(matches!(
            store.update_work(work.id, &film, Some(v)),
            Err(StoreError::Conflict { .. })
        ));

        let copy_id = work.copies[0].id;
        let photo = store
            .add_photo(copy_id, &NewImage::new(JPEG, ImageKind::Jpeg))
            .unwrap();
        assert_eq!(store.photo_data(photo.id).unwrap().unwrap().1, JPEG);
        store
            .set_photo_alt(photo.id, Some("Front of the DVD case"))
            .unwrap();

        let cover = NewCover {
            source: CoverSource::Upload,
            source_photo_id: None,
            generator: None,
            status: CoverStatus::Accepted,
        };
        let first = store
            .add_cover(work.id, &NewImage::new(JPEG, ImageKind::Jpeg), &cover)
            .unwrap();
        let second = store
            .add_cover(work.id, &NewImage::new(JPEG, ImageKind::Jpeg), &cover)
            .unwrap();
        let loaded = store.get_work(work.id).unwrap().unwrap();
        assert_eq!(loaded.cover().unwrap().id, second.id);
        store
            .set_cover_status(first.id, CoverStatus::Accepted)
            .unwrap();
        let loaded = store.get_work(work.id).unwrap().unwrap();
        assert_eq!(loaded.cover().unwrap().id, first.id);
        assert_eq!(loaded.photo_count(), 1);

        let files = |d: &str| std::fs::read_dir(dir.0.join(d)).unwrap().count();
        assert_eq!(files("photos"), 1);
        assert_eq!(files("covers"), 2);
        store.delete_work(work.id).unwrap();
        assert_eq!(files("photos"), 0);
        assert_eq!(files("covers"), 0);
        assert!(store.get_work(work.id).unwrap().is_none());
        assert!(matches!(
            store.delete_work(work.id),
            Err(StoreError::NotFound)
        ));
    }

    #[test]
    fn category_change_must_fit_copies() {
        let dir = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        let book = work_input(Category::Book, &[("title", "Watchmen")]);
        let work = store
            .create_work(
                &book,
                &[copy_input(Category::Book, &[("format", "hardcover")])],
            )
            .unwrap();
        let as_gn = WorkInput {
            category: Category::GraphicNovel,
            ..book.clone()
        };
        // Hardcover exists in both categories.
        assert_eq!(
            store.update_work(work.id, &as_gn, None).unwrap().category,
            Category::GraphicNovel
        );
        let as_game = WorkInput {
            category: Category::VideoGame,
            ..book
        };
        assert!(matches!(
            store.update_work(work.id, &as_game, None),
            Err(StoreError::Invalid(_))
        ));
    }

    #[test]
    fn migrates_version_1_items() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch(MIGRATIONS[0]).unwrap();
        tx.pragma_update(None, "user_version", 1).unwrap();
        tx.commit().unwrap();
        conn.execute_batch(
            "INSERT INTO items (id, title, media_type, platform, creator, release_year, identifier, \
               condition, location, notes, created_at) VALUES \
               (1, 'Zelda', 'video_game', 'Nintendo Switch', 'Nintendo', 2017, NULL, 'Like new', 'Shelf', NULL, '2025-01-01T00:00:00Z'), \
               (2, 'Alien', 'blu_ray', NULL, 'Ridley Scott', 1979, '0123', NULL, NULL, 'Steelbook', '2025-01-02T00:00:00Z'), \
               (3, 'Halo', 'video_game', 'Xbox One', NULL, NULL, NULL, 'Mint?', NULL, NULL, '2025-01-03T00:00:00Z'), \
               (4, 'Dune', 'book', 'Kindle', 'Frank Herbert', 1965, NULL, NULL, NULL, 'Signed', '2025-01-04T00:00:00Z'); \
             INSERT INTO photos (id, item_id, file_name, content_type, byte_size) VALUES (7, 2, 'abc.jpg', 'image/jpeg', 3);",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let dir = TempDir::new();
        let mut store = SqliteStore {
            conn,
            path: ":memory:".into(),
            photos_dir: dir.0.clone(),
            covers_dir: dir.0.clone(),
            works_cache: None,
        };
        let works = store.list_works().unwrap();
        assert_eq!(works.len(), 4);
        let zelda = &works[0];
        assert_eq!(zelda.category, Category::VideoGame);
        assert_eq!(zelda.year, Some(2017));
        assert_eq!(zelda.creators, ["Nintendo"]);
        assert_eq!(zelda.created_at, "2025-01-01T00:00:00Z");
        assert_eq!(zelda.copies[0].format, Format::Cartridge);
        assert_eq!(zelda.copies[0].platform.as_deref(), Some("Nintendo Switch"));
        assert_eq!(zelda.copies[0].condition.as_deref(), Some("like_new"));
        let alien = &works[1];
        assert_eq!(alien.category, Category::FilmTv);
        assert_eq!(alien.copies[0].format, Format::BluRay);
        assert_eq!(alien.copies[0].identifier.as_deref(), Some("0123"));
        assert_eq!(alien.copies[0].notes.as_deref(), Some("Steelbook"));
        assert_eq!(alien.copies[0].photos[0].id, 7);
        assert_eq!(works[2].copies[0].format, Format::Disc);
        assert_eq!(works[2].copies[0].condition, None);
        assert_eq!(
            works[3].copies[0].notes.as_deref(),
            Some("Signed\nPlatform: Kindle")
        );
        let version: i64 = store
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        // New ids continue after the migrated ones.
        let next = store
            .create_work(&work_input(Category::Other, &[("title", "X")]), &[])
            .unwrap();
        assert_eq!(next.id, 5);
    }

    #[test]
    fn migrates_title_seasons_to_packages() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch(MIGRATIONS[0]).unwrap();
        tx.execute_batch(MIGRATIONS[1]).unwrap();
        tx.pragma_update(None, "user_version", 2).unwrap();
        tx.commit().unwrap();
        conn.execute_batch(
            r#"INSERT INTO works (id, category, title, details) VALUES
                 (1, 'film_tv', 'Breaking Bad', '{"kind":"tv_season","season":2}'),
                 (2, 'film_tv', 'Alien', '{"kind":"film"}');
               INSERT INTO copies (id, work_id, format, details) VALUES
                 (1, 1, 'blu_ray', '{"discs":3}'),
                 (2, 1, 'dvd', '{"contents":"complete_series"}'),
                 (3, 2, 'dvd', '{}');"#,
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let dir = TempDir::new();
        let mut store = SqliteStore {
            conn,
            path: ":memory:".into(),
            photos_dir: dir.0.clone(),
            covers_dir: dir.0.clone(),
            works_cache: None,
        };
        let works = store.list_works().unwrap();
        let bb = works.iter().find(|w| w.id == 1).unwrap();
        assert!(!bb.details.contains_key("season"));
        assert_eq!(bb.details["kind"], "tv_series");
        assert_eq!(bb.copies[0].details["contents"], "season");
        assert_eq!(bb.copies[0].details["season"], 2);
        assert_eq!(bb.copies[0].details["discs"], 3);
        assert_eq!(bb.copies[0].contents_label().as_deref(), Some("Season 2"));
        // A copy that already says what it holds is left alone.
        assert_eq!(bb.copies[1].details["contents"], "complete_series");
        assert!(!bb.copies[1].details.contains_key("season"));
        let alien = works.iter().find(|w| w.id == 2).unwrap();
        assert!(alien.copies[0].details.is_empty());
        assert_eq!(alien.details["kind"], "film");
    }

    #[test]
    fn tokens_and_integrations() {
        let dir = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        let token = store.create_token("phone", Scope::Read, "hash1").unwrap();
        assert_eq!(store.use_token("hash1").unwrap().unwrap().id, token.id);
        assert!(store.use_token("nope").unwrap().is_none());
        store.revoke_token(token.id).unwrap();
        assert!(store.use_token("hash1").unwrap().is_none());

        let mut config = IntegrationConfig {
            id: 0,
            kind: "jellyfin".into(),
            name: "Home".into(),
            base_url: "http://jf.local".into(),
            credential: "key".into(),
            settings: Map::new(),
            last_sync_at: None,
            last_sync_status: None,
        };
        config.id = store.save_integration(&config).unwrap();
        store.record_sync(config.id, "ok").unwrap();
        let loaded = store.get_integration(config.id).unwrap().unwrap();
        assert_eq!(loaded.credential, "key");
        assert_eq!(loaded.last_sync_status.as_deref(), Some("ok"));
        store.delete_integration(config.id).unwrap();
        assert!(store.list_integrations().unwrap().is_empty());
    }

    #[test]
    fn works_cache_sees_own_and_other_connections_changes() {
        let dir = TempDir::new();
        let path = dir.0.join("media.sqlite3");
        let mut a = SqliteStore::open(&path).unwrap();
        let mut b = SqliteStore::open(&path).unwrap();
        let input = |title: &str| work_input(Category::Book, &[("title", title)]);
        assert!(a.list_works().unwrap().is_empty());

        // A change through the same connection.
        let dune = a.create_work(&input("Dune"), &[]).unwrap();
        assert_eq!(a.list_works().unwrap().len(), 1);

        // A change through another connection (another worker).
        b.create_work(&input("Emma"), &[]).unwrap();
        assert_eq!(a.list_works().unwrap().len(), 2);

        // Updates and deletes too.
        a.list_works().unwrap();
        b.update_work(dune.id, &input("Dune Messiah"), None)
            .unwrap();
        assert!(
            a.list_works()
                .unwrap()
                .iter()
                .any(|w| w.title == "Dune Messiah")
        );
        b.delete_work(dune.id).unwrap();
        assert_eq!(a.list_works().unwrap().len(), 1);
    }
}
