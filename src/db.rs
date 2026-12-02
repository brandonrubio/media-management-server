//! SQLite storage.

use std::path::Path;
use std::time::Duration;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::model::{Item, MediaType, NewItem, Photo};

pub type Result<T> = rusqlite::Result<T>;

/// Schema migrations, applied in order. `PRAGMA user_version` records how
/// many have run. Never edit a released migration; append a new one.
const MIGRATIONS: &[&str] = &[r"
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
"];

/// Opens (creating if needed) the database file with recommended settings.
pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    // WAL lets readers proceed while a write is in progress.
    conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
    configure(&conn)?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_in_memory() -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&mut conn)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

/// Brings the schema up to date.
pub fn migrate(conn: &mut Connection) -> Result<()> {
    let applied: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(applied.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (index + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

impl ToSql for MediaType {
    fn to_sql(&self) -> Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.key()))
    }
}

impl FromSql for MediaType {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let key = value.as_str()?;
        Self::from_key(key)
            .ok_or_else(|| FromSqlError::Other(format!("unknown media type {key:?}").into()))
    }
}

/// Result orderings offered in the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Relevance,
    Title,
    Newest,
    Year,
}

impl Sort {
    pub const ALL: [Self; 4] = [Self::Relevance, Self::Title, Self::Newest, Self::Year];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Title => "title",
            Self::Newest => "newest",
            Self::Year => "year",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Best match (when searching)",
            Self::Title => "Title (A to Z)",
            Self::Newest => "Recently added",
            Self::Year => "Release year (newest first)",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// A fixed SQL fragment; never built from user input.
    const fn order_by(self) -> &'static str {
        match self {
            Self::Relevance | Self::Title => "i.title COLLATE NOCASE, i.id",
            Self::Newest => "i.created_at DESC, i.id DESC",
            Self::Year => "i.release_year IS NULL, i.release_year DESC, i.title COLLATE NOCASE",
        }
    }
}

/// Exact-match filters applied in SQL before fuzzy search.
#[derive(Debug, Default)]
pub struct ItemFilter<'a> {
    pub media_type: Option<MediaType>,
    pub platform: Option<&'a str>,
}

const ITEM_COLUMNS: &str = "i.id, i.title, i.media_type, i.platform, i.creator, i.release_year, \
    i.identifier, i.condition, i.location, i.notes, i.created_at, i.updated_at, \
    (SELECT COUNT(*) FROM photos p WHERE p.item_id = i.id)";

fn item_from_row(row: &Row<'_>) -> Result<Item> {
    Ok(Item {
        id: row.get(0)?,
        title: row.get(1)?,
        media_type: row.get(2)?,
        platform: row.get(3)?,
        creator: row.get(4)?,
        release_year: row.get(5)?,
        identifier: row.get(6)?,
        condition: row.get(7)?,
        location: row.get(8)?,
        notes: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
        photo_count: row.get(12)?,
    })
}

pub fn list_items(conn: &Connection, filter: &ItemFilter<'_>, sort: Sort) -> Result<Vec<Item>> {
    let sql = format!(
        "SELECT {ITEM_COLUMNS} FROM items i \
         WHERE (?1 IS NULL OR i.media_type = ?1) \
           AND (?2 IS NULL OR i.platform = ?2 COLLATE NOCASE) \
         ORDER BY {}",
        sort.order_by()
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(params![filter.media_type, filter.platform], item_from_row)?;
    rows.collect()
}

pub fn get_item(conn: &Connection, id: i64) -> Result<Option<Item>> {
    conn.prepare_cached(&format!(
        "SELECT {ITEM_COLUMNS} FROM items i WHERE i.id = ?1"
    ))?
    .query_row([id], item_from_row)
    .optional()
}

pub fn insert_item(conn: &Connection, item: &NewItem) -> Result<i64> {
    conn.prepare_cached(
        "INSERT INTO items (title, media_type, platform, creator, release_year, identifier, \
         condition, location, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?
    .execute(params![
        item.title,
        item.media_type,
        item.platform,
        item.creator,
        item.release_year,
        item.identifier,
        item.condition,
        item.location,
        item.notes
    ])?;
    Ok(conn.last_insert_rowid())
}

/// Returns false if no item has this id.
pub fn update_item(conn: &Connection, id: i64, item: &NewItem) -> Result<bool> {
    let changed = conn
        .prepare_cached(
            "UPDATE items SET title = ?2, media_type = ?3, platform = ?4, creator = ?5, \
             release_year = ?6, identifier = ?7, condition = ?8, location = ?9, notes = ?10, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
        )?
        .execute(params![
            id,
            item.title,
            item.media_type,
            item.platform,
            item.creator,
            item.release_year,
            item.identifier,
            item.condition,
            item.location,
            item.notes
        ])?;
    Ok(changed == 1)
}

/// Deletes an item and its photo rows; returns the photo file names to remove
/// from disk, or `None` if the item did not exist.
pub fn delete_item(conn: &mut Connection, id: i64) -> Result<Option<Vec<String>>> {
    let tx = conn.transaction()?;
    let files = {
        let mut stmt = tx.prepare_cached("SELECT file_name FROM photos WHERE item_id = ?1")?;
        stmt.query_map([id], |row| row.get(0))?
            .collect::<Result<Vec<String>>>()?
    };
    if tx.execute("DELETE FROM items WHERE id = ?1", [id])? == 0 {
        return Ok(None);
    }
    tx.commit()?;
    Ok(Some(files))
}

/// Item counts per media type, in [`MediaType::ALL`] order, including zeros.
pub fn type_counts(conn: &Connection) -> Result<Vec<(MediaType, i64)>> {
    let mut stmt =
        conn.prepare_cached("SELECT media_type, COUNT(*) FROM items GROUP BY media_type")?;
    let found = stmt
        .query_map([], |row| {
            Ok((row.get::<_, MediaType>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(MediaType::ALL
        .into_iter()
        .map(|t| {
            (
                t,
                found.iter().find(|(f, _)| *f == t).map_or(0, |(_, n)| *n),
            )
        })
        .collect())
}

/// Distinct platforms (case-insensitively) with item counts.
pub fn platforms(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT MIN(platform), COUNT(*) FROM items WHERE platform IS NOT NULL \
         GROUP BY platform COLLATE NOCASE ORDER BY 1 COLLATE NOCASE",
    )?;
    stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

const PHOTO_COLUMNS: &str = "id, item_id, file_name, content_type, original_name, created_at";

fn photo_from_row(row: &Row<'_>) -> Result<Photo> {
    Ok(Photo {
        id: row.get(0)?,
        item_id: row.get(1)?,
        file_name: row.get(2)?,
        content_type: row.get(3)?,
        original_name: row.get(4)?,
        created_at: row.get(5)?,
    })
}

pub fn photos_for_item(conn: &Connection, item_id: i64) -> Result<Vec<Photo>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {PHOTO_COLUMNS} FROM photos WHERE item_id = ?1 ORDER BY id"
    ))?;
    stmt.query_map([item_id], photo_from_row)?.collect()
}

pub fn get_photo(conn: &Connection, id: i64) -> Result<Option<Photo>> {
    conn.prepare_cached(&format!("SELECT {PHOTO_COLUMNS} FROM photos WHERE id = ?1"))?
        .query_row([id], photo_from_row)
        .optional()
}

pub fn insert_photo(
    conn: &Connection,
    item_id: i64,
    file_name: &str,
    content_type: &str,
    original_name: &str,
    byte_size: usize,
) -> Result<i64> {
    let original_name = Some(original_name).filter(|n| !n.is_empty());
    conn.prepare_cached(
        "INSERT INTO photos (item_id, file_name, content_type, original_name, byte_size) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![
        item_id,
        file_name,
        content_type,
        original_name,
        byte_size as i64
    ])?;
    Ok(conn.last_insert_rowid())
}

/// Deletes a photo row and returns it, or `None` if it did not exist.
pub fn delete_photo(conn: &Connection, id: i64) -> Result<Option<Photo>> {
    let photo = get_photo(conn, id)?;
    if photo.is_some() {
        conn.execute("DELETE FROM photos WHERE id = ?1", [id])?;
    }
    Ok(photo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(title: &str, platform: &str) -> NewItem {
        NewItem {
            title: title.into(),
            media_type: MediaType::VideoGame,
            platform: Some(platform.into()),
            creator: None,
            release_year: Some(2017),
            identifier: None,
            condition: None,
            location: None,
            notes: None,
        }
    }

    #[test]
    fn crud_and_filters() {
        let mut conn = open_in_memory().unwrap();
        let zelda = insert_item(&conn, &game("Zelda", "Nintendo Switch")).unwrap();
        insert_item(&conn, &game("Bloodborne", "PlayStation 4")).unwrap();
        insert_item(&conn, &game("Mario", "nintendo switch")).unwrap();

        let switch = ItemFilter {
            platform: Some("NINTENDO SWITCH"),
            ..ItemFilter::default()
        };
        let titles: Vec<_> = list_items(&conn, &switch, Sort::Title)
            .unwrap()
            .into_iter()
            .map(|i| i.title)
            .collect();
        assert_eq!(titles, ["Mario", "Zelda"]);

        let books = ItemFilter {
            media_type: Some(MediaType::Book),
            ..ItemFilter::default()
        };
        assert!(list_items(&conn, &books, Sort::Title).unwrap().is_empty());

        assert_eq!(platforms(&conn).unwrap().len(), 2);
        let counts = type_counts(&conn).unwrap();
        assert_eq!(counts.len(), MediaType::ALL.len());
        assert!(counts.contains(&(MediaType::VideoGame, 3)));

        let mut changed = game("Zelda: BotW", "Nintendo Switch");
        changed.notes = Some("Day one edition".into());
        assert!(update_item(&conn, zelda, &changed).unwrap());
        assert!(!update_item(&conn, 999, &changed).unwrap());
        assert_eq!(
            get_item(&conn, zelda).unwrap().unwrap().notes.as_deref(),
            Some("Day one edition")
        );

        insert_photo(&conn, zelda, "abc.jpg", "image/jpeg", "box.jpg", 3).unwrap();
        assert_eq!(get_item(&conn, zelda).unwrap().unwrap().photo_count, 1);
        assert_eq!(
            delete_item(&mut conn, zelda).unwrap(),
            Some(vec!["abc.jpg".to_owned()])
        );
        assert!(get_item(&conn, zelda).unwrap().is_none());
        assert_eq!(delete_item(&mut conn, zelda).unwrap(), None);
    }

    #[test]
    fn migrations_are_idempotent() {
        let mut conn = open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
    }
}
