//! SQLite persistence.
//!
//! * One file per profile, WAL journal (concurrent readers, e.g. iOS share extension).
//! * FTS5 with the trigram tokenizer: substring search ("ithub" finds "github"), which is
//!   what people expect from a clipboard search box. Encrypted items have no plaintext and
//!   are therefore never indexed.
//! * Schema changes are append-only migrations keyed by `PRAGMA user_version`.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter, types::Value};

use crate::clock::Millis;
use crate::error::Result;
use crate::model::{Category, CategoryCount, Clip, ClipCursor, HistoryQuery, ImageRef, SensitiveKind, Snippet};

const MIGRATIONS: &[&str] = &[
    // v1 — initial schema
    r#"
    CREATE TABLE meta (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );

    CREATE TABLE clips (
        id              TEXT PRIMARY KEY NOT NULL,
        category        INTEGER NOT NULL,
        created_at      INTEGER NOT NULL,
        last_used_at    INTEGER NOT NULL,
        use_count       INTEGER NOT NULL DEFAULT 1,
        pinned          INTEGER NOT NULL DEFAULT 0,
        title           TEXT,
        text            TEXT,
        html            TEXT,
        preview         TEXT NOT NULL DEFAULT '',
        sensitive_kind  INTEGER,
        sensitive_hint  TEXT,
        sealed          BLOB,
        image_hash      TEXT,
        image_width     INTEGER,
        image_height    INTEGER,
        image_bytes     INTEGER,
        files           TEXT,
        source_app_id   TEXT,
        source_app_name TEXT,
        content_hash    TEXT,
        version         TEXT NOT NULL,
        deleted         INTEGER NOT NULL DEFAULT 0,
        dirty           INTEGER NOT NULL DEFAULT 1
    );
    CREATE UNIQUE INDEX clips_content_hash ON clips(content_hash)
        WHERE deleted = 0 AND content_hash IS NOT NULL;
    CREATE INDEX clips_recent   ON clips(deleted, last_used_at DESC, id DESC);
    CREATE INDEX clips_category ON clips(deleted, category, last_used_at DESC);
    CREATE INDEX clips_dirty    ON clips(dirty) WHERE dirty = 1;
    CREATE INDEX clips_image    ON clips(image_hash) WHERE image_hash IS NOT NULL;

    CREATE VIRTUAL TABLE clips_fts USING fts5(
        text, title, source_app_name, files,
        content = 'clips', content_rowid = 'rowid',
        tokenize = 'trigram'
    );
    CREATE TRIGGER clips_ai AFTER INSERT ON clips BEGIN
        INSERT INTO clips_fts(rowid, text, title, source_app_name, files)
        VALUES (new.rowid, new.text, new.title, new.source_app_name, new.files);
    END;
    CREATE TRIGGER clips_ad AFTER DELETE ON clips BEGIN
        INSERT INTO clips_fts(clips_fts, rowid, text, title, source_app_name, files)
        VALUES ('delete', old.rowid, old.text, old.title, old.source_app_name, old.files);
    END;
    CREATE TRIGGER clips_au AFTER UPDATE OF text, title, source_app_name, files ON clips BEGIN
        INSERT INTO clips_fts(clips_fts, rowid, text, title, source_app_name, files)
        VALUES ('delete', old.rowid, old.text, old.title, old.source_app_name, old.files);
        INSERT INTO clips_fts(rowid, text, title, source_app_name, files)
        VALUES (new.rowid, new.text, new.title, new.source_app_name, new.files);
    END;

    CREATE TABLE snippets (
        id          TEXT PRIMARY KEY NOT NULL,
        title       TEXT NOT NULL,
        body        TEXT NOT NULL,
        keyword     TEXT,
        folder      TEXT,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL,
        use_count   INTEGER NOT NULL DEFAULT 0,
        version     TEXT NOT NULL,
        deleted     INTEGER NOT NULL DEFAULT 0,
        dirty       INTEGER NOT NULL DEFAULT 1
    );
    CREATE UNIQUE INDEX snippets_keyword ON snippets(keyword)
        WHERE deleted = 0 AND keyword IS NOT NULL;

    CREATE TABLE blobs (
        hash      TEXT PRIMARY KEY NOT NULL,
        byte_size INTEGER NOT NULL,
        uploaded  INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE sync_cursors (
        device_id TEXT PRIMARY KEY NOT NULL,
        last_seq  INTEGER NOT NULL
    );
    "#,
];

const CLIP_COLUMNS: &str = "id, category, created_at, last_used_at, use_count, pinned, title, text, html, \
     preview, sensitive_kind, sensitive_hint, sealed, image_hash, image_width, image_height, \
     image_bytes, files, source_app_id, source_app_name, content_hash, version, deleted";

const SNIPPET_COLUMNS: &str = "id, title, body, keyword, folder, created_at, updated_at, use_count, version, deleted";

pub struct Store {
    conn: Connection,
}

/// What a purge removed, so the caller can delete orphaned blob files.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Purged {
    pub count: u32,
    pub image_hashes: Vec<String>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "secure_delete", "ON")?; // overwrite deleted secrets on disk
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let current: i64 = self.conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Runs `f` in a single transaction (all-or-nothing, and much faster for batches).
    pub fn transaction<T>(&mut self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    // -----------------------------------------------------------------------
    // Meta key/value
    // -----------------------------------------------------------------------

    pub fn meta_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn meta_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    pub fn meta_delete(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Clips
    // -----------------------------------------------------------------------

    /// Inserts or fully replaces a clip. `dirty` marks it for upload by sync.
    pub fn upsert_clip(&self, c: &Clip, dirty: bool) -> Result<()> {
        let files = if c.files.is_empty() { None } else { Some(serde_json::to_string(&c.files)?) };
        let img = c.image.as_ref();
        self.conn.execute(
            &format!(
                "INSERT INTO clips ({CLIP_COLUMNS}, dirty) VALUES
                 (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                  ?19, ?20, ?21, ?22, ?23, ?24)
                 ON CONFLICT(id) DO UPDATE SET
                   category = excluded.category, created_at = excluded.created_at,
                   last_used_at = excluded.last_used_at, use_count = excluded.use_count,
                   pinned = excluded.pinned, title = excluded.title, text = excluded.text,
                   html = excluded.html, preview = excluded.preview,
                   sensitive_kind = excluded.sensitive_kind, sensitive_hint = excluded.sensitive_hint,
                   sealed = excluded.sealed, image_hash = excluded.image_hash,
                   image_width = excluded.image_width, image_height = excluded.image_height,
                   image_bytes = excluded.image_bytes, files = excluded.files,
                   source_app_id = excluded.source_app_id, source_app_name = excluded.source_app_name,
                   content_hash = excluded.content_hash, version = excluded.version,
                   deleted = excluded.deleted, dirty = excluded.dirty"
            ),
            params![
                c.id,
                c.category.to_db(),
                c.created_at,
                c.last_used_at,
                c.use_count,
                c.pinned,
                c.title,
                c.text,
                c.html,
                c.preview,
                c.sensitive.map(SensitiveKind::to_db),
                c.sensitive_hint,
                c.sealed,
                img.map(|i| &i.hash),
                img.map(|i| i.width),
                img.map(|i| i.height),
                img.map(|i| i.byte_size as i64),
                files,
                c.source_app_id,
                c.source_app_name,
                c.content_hash,
                c.version,
                c.deleted,
                dirty,
            ],
        )?;
        Ok(())
    }

    pub fn get_clip(&self, id: &str) -> Result<Option<Clip>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {CLIP_COLUMNS} FROM clips WHERE id = ?1"), [id], clip_from_row)
            .optional()?)
    }

    pub fn find_live_by_hash(&self, hash: &str) -> Result<Option<Clip>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {CLIP_COLUMNS} FROM clips WHERE content_hash = ?1 AND deleted = 0"),
                [hash],
                clip_from_row,
            )
            .optional()?)
    }

    pub fn query(&self, q: &HistoryQuery) -> Result<Vec<Clip>> {
        let mut sql = format!("SELECT {CLIP_COLUMNS} FROM clips c WHERE c.deleted = 0");
        let mut args: Vec<Value> = Vec::new();

        if !q.categories.is_empty() {
            let marks = vec!["?"; q.categories.len()].join(",");
            sql.push_str(&format!(" AND c.category IN ({marks})"));
            args.extend(q.categories.iter().map(|c| Value::Integer(c.to_db())));
        }
        if q.pinned_only {
            sql.push_str(" AND c.pinned = 1");
        }
        if q.sensitive_only {
            sql.push_str(" AND c.sensitive_kind IS NOT NULL");
        }
        if let Some(search) = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let (long, short): (Vec<&str>, Vec<&str>) = search.split_whitespace().partition(|t| t.chars().count() >= 3);
            if !long.is_empty() {
                // Each term quoted → literal substring match, implicit AND.
                let fts = long.iter().map(|t| format!("\"{}\"", t.replace('"', "\"\""))).collect::<Vec<_>>().join(" ");
                sql.push_str(" AND c.rowid IN (SELECT rowid FROM clips_fts WHERE clips_fts MATCH ?)");
                args.push(Value::Text(fts));
            }
            for term in short {
                let like = format!("%{}%", term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
                sql.push_str(
                    " AND (IFNULL(c.text, '') LIKE ? ESCAPE '\\' OR IFNULL(c.title, '') LIKE ? ESCAPE '\\' \
                     OR IFNULL(c.files, '') LIKE ? ESCAPE '\\')",
                );
                args.extend([Value::Text(like.clone()), Value::Text(like.clone()), Value::Text(like)]);
            }
        }
        if let Some(ClipCursor { last_used_at, id }) = &q.after {
            sql.push_str(" AND (c.last_used_at < ? OR (c.last_used_at = ? AND c.id < ?))");
            args.extend([Value::Integer(*last_used_at), Value::Integer(*last_used_at), Value::Text(id.clone())]);
        }
        sql.push_str(" ORDER BY c.last_used_at DESC, c.id DESC LIMIT ?");
        args.push(Value::Integer(i64::from(if q.limit == 0 { 100 } else { q.limit })));

        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn counts(&self) -> Result<CategoryCount> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT category, COUNT(*), SUM(pinned), SUM(sensitive_kind IS NOT NULL)
             FROM clips WHERE deleted = 0 GROUP BY category",
        )?;
        let mut out = CategoryCount::default();
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, u32>(1)?, r.get::<_, u32>(2)?, r.get::<_, u32>(3)?))
        })?;
        for row in rows {
            let (cat, n, pinned, sensitive) = row?;
            out.total += n;
            out.pinned += pinned;
            out.sensitive += sensitive;
            out.per_category.push((Category::from_db(cat), n));
        }
        out.per_category.sort_by_key(|(c, _)| c.to_db());
        Ok(out)
    }

    /// Ids of live, non-pinned clips last used before `cutoff`.
    pub fn purge_unpinned_before(&self, cutoff: Millis) -> Result<Purged> {
        self.purge_where("deleted = 0 AND pinned = 0 AND last_used_at < ?1", params![cutoff])
    }

    /// Unprotected (plaintext) sensitive items older than `cutoff`.
    pub fn purge_plain_sensitive_before(&self, cutoff: Millis) -> Result<Purged> {
        self.purge_where(
            "deleted = 0 AND sensitive_kind IS NOT NULL AND sealed IS NULL AND pinned = 0 AND last_used_at < ?1",
            params![cutoff],
        )
    }

    /// Keeps at most `max` live unpinned items (oldest removed first).
    pub fn purge_beyond_count(&self, max: u32) -> Result<Purged> {
        self.purge_where(
            "id IN (SELECT id FROM clips WHERE deleted = 0 AND pinned = 0
                    ORDER BY last_used_at DESC, id DESC LIMIT -1 OFFSET ?1)",
            params![max],
        )
    }

    /// Tombstones older than `cutoff` that were already uploaded can be forgotten.
    pub fn forget_tombstones_before(&self, cutoff: Millis) -> Result<u32> {
        let n =
            self.conn.execute("DELETE FROM clips WHERE deleted = 1 AND dirty = 0 AND last_used_at < ?1", [cutoff])?;
        let m =
            self.conn.execute("DELETE FROM snippets WHERE deleted = 1 AND dirty = 0 AND updated_at < ?1", [cutoff])?;
        Ok((n + m) as u32)
    }

    /// Local hard delete (retention). Not synced: every device applies its own retention.
    fn purge_where(&self, condition: &str, args: impl rusqlite::Params + Clone) -> Result<Purged> {
        let mut stmt =
            self.conn.prepare(&format!("SELECT image_hash FROM clips WHERE {condition} AND image_hash IS NOT NULL"))?;
        let image_hashes =
            stmt.query_map(args.clone(), |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let count = self.conn.execute(&format!("DELETE FROM clips WHERE {condition}"), args)? as u32;
        Ok(Purged { count, image_hashes })
    }

    /// Replaces the clip by a tombstone that only keeps what sync needs.
    pub fn tombstone_clip(&self, id: &str, version: &str, at: Millis, dirty: bool) -> Result<Option<String>> {
        let image: Option<Option<String>> =
            self.conn.query_row("SELECT image_hash FROM clips WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        self.conn.execute(
            "UPDATE clips SET deleted = 1, text = NULL, html = NULL, preview = '', title = NULL,
               sealed = NULL, sensitive_hint = NULL, image_hash = NULL, files = NULL,
               source_app_id = NULL, source_app_name = NULL, content_hash = NULL, pinned = 0,
               last_used_at = ?3, version = ?2, dirty = ?4
             WHERE id = ?1",
            params![id, version, at, dirty],
        )?;
        Ok(image.flatten())
    }

    /// Ids (and versions) of every live clip matching `pinned`; used by "clear history".
    pub fn live_clip_ids(&self, include_pinned: bool) -> Result<Vec<String>> {
        let sql = if include_pinned {
            "SELECT id FROM clips WHERE deleted = 0"
        } else {
            "SELECT id FROM clips WHERE deleted = 0 AND pinned = 0"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let ids = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }

    pub fn plain_sensitive_clips(&self) -> Result<Vec<Clip>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CLIP_COLUMNS} FROM clips WHERE deleted = 0 AND sensitive_kind IS NOT NULL AND sealed IS NULL"
        ))?;
        let rows = stmt.query_map([], clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_sealed_clips(&self) -> Result<u32> {
        Ok(self.conn.execute("DELETE FROM clips WHERE sealed IS NOT NULL", [])? as u32)
    }

    pub fn image_in_use(&self, hash: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM clips WHERE image_hash = ?1 AND deleted = 0 LIMIT 1", [hash], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn dirty_clips(&self, limit: u32) -> Result<Vec<Clip>> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("SELECT {CLIP_COLUMNS} FROM clips WHERE dirty = 1 ORDER BY version LIMIT ?1"))?;
        let rows = stmt.query_map([limit], clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Marks a clip as uploaded unless it changed since `version` was read.
    pub fn mark_clip_clean(&self, id: &str, version: &str) -> Result<()> {
        self.conn.execute("UPDATE clips SET dirty = 0 WHERE id = ?1 AND version = ?2", [id, version])?;
        Ok(())
    }

    /// Every clip (live or tombstone) whose current version was authored by `node`.
    pub fn clips_authored_by(&self, node: &str) -> Result<Vec<Clip>> {
        let mut stmt =
            self.conn.prepare(&format!("SELECT {CLIP_COLUMNS} FROM clips WHERE version LIKE ?1 ESCAPE '\\'"))?;
        let pattern = format!("%:{}", node.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let rows = stmt.query_map([pattern], clip_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // -----------------------------------------------------------------------
    // Snippets
    // -----------------------------------------------------------------------

    pub fn upsert_snippet(&self, s: &Snippet, dirty: bool) -> Result<()> {
        self.conn.execute(
            &format!(
                "INSERT INTO snippets ({SNIPPET_COLUMNS}, dirty) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET title = excluded.title, body = excluded.body,
                   keyword = excluded.keyword, folder = excluded.folder, created_at = excluded.created_at,
                   updated_at = excluded.updated_at, use_count = excluded.use_count,
                   version = excluded.version, deleted = excluded.deleted, dirty = excluded.dirty"
            ),
            params![
                s.id,
                s.title,
                s.body,
                s.keyword,
                s.folder,
                s.created_at,
                s.updated_at,
                s.use_count,
                s.version,
                s.deleted,
                dirty
            ],
        )?;
        Ok(())
    }

    pub fn get_snippet(&self, id: &str) -> Result<Option<Snippet>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {SNIPPET_COLUMNS} FROM snippets WHERE id = ?1"), [id], snippet_from_row)
            .optional()?)
    }

    pub fn find_snippet_by_keyword(&self, keyword: &str) -> Result<Option<Snippet>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {SNIPPET_COLUMNS} FROM snippets WHERE keyword = ?1 AND deleted = 0"),
                [keyword],
                snippet_from_row,
            )
            .optional()?)
    }

    pub fn list_snippets(&self, search: Option<&str>) -> Result<Vec<Snippet>> {
        let base = format!("SELECT {SNIPPET_COLUMNS} FROM snippets WHERE deleted = 0");
        let order = " ORDER BY IFNULL(folder, ''), use_count DESC, title COLLATE NOCASE";
        match search.map(str::trim).filter(|s| !s.is_empty()) {
            None => {
                let mut stmt = self.conn.prepare_cached(&format!("{base}{order}"))?;
                let rows = stmt.query_map([], snippet_from_row)?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            }
            Some(s) => {
                let like = format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
                let mut stmt = self.conn.prepare_cached(&format!(
                    "{base} AND (title LIKE ?1 ESCAPE '\\' OR body LIKE ?1 ESCAPE '\\' OR IFNULL(keyword, '') LIKE ?1 ESCAPE '\\' OR IFNULL(folder, '') LIKE ?1 ESCAPE '\\'){order}"
                ))?;
                let rows = stmt.query_map([like], snippet_from_row)?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            }
        }
    }

    pub fn dirty_snippets(&self) -> Result<Vec<Snippet>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {SNIPPET_COLUMNS} FROM snippets WHERE dirty = 1"))?;
        let rows = stmt.query_map([], snippet_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn mark_snippet_clean(&self, id: &str, version: &str) -> Result<()> {
        self.conn.execute("UPDATE snippets SET dirty = 0 WHERE id = ?1 AND version = ?2", [id, version])?;
        Ok(())
    }

    pub fn snippets_authored_by(&self, node: &str) -> Result<Vec<Snippet>> {
        let mut stmt =
            self.conn.prepare(&format!("SELECT {SNIPPET_COLUMNS} FROM snippets WHERE version LIKE ?1 ESCAPE '\\'"))?;
        let pattern = format!("%:{}", node.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let rows = stmt.query_map([pattern], snippet_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // -----------------------------------------------------------------------
    // Blobs & sync bookkeeping
    // -----------------------------------------------------------------------

    pub fn register_blob(&self, hash: &str, byte_size: u64, uploaded: bool) -> Result<()> {
        self.conn.execute(
            "INSERT INTO blobs(hash, byte_size, uploaded) VALUES (?1, ?2, ?3)
             ON CONFLICT(hash) DO UPDATE SET uploaded = MAX(uploaded, excluded.uploaded)",
            params![hash, byte_size as i64, uploaded],
        )?;
        Ok(())
    }

    pub fn blob_uploaded(&self, hash: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT uploaded FROM blobs WHERE hash = ?1", [hash], |r| r.get::<_, bool>(0))
            .optional()?
            .unwrap_or(false))
    }

    pub fn forget_blob(&self, hash: &str) -> Result<()> {
        self.conn.execute("DELETE FROM blobs WHERE hash = ?1", [hash])?;
        Ok(())
    }

    pub fn sync_cursor(&self, device_id: &str) -> Result<u64> {
        Ok(self
            .conn
            .query_row("SELECT last_seq FROM sync_cursors WHERE device_id = ?1", [device_id], |r| r.get::<_, i64>(0))
            .optional()?
            .unwrap_or(0) as u64)
    }

    pub fn set_sync_cursor(&self, device_id: &str, seq: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync_cursors(device_id, last_seq) VALUES (?1, ?2)
             ON CONFLICT(device_id) DO UPDATE SET last_seq = excluded.last_seq",
            params![device_id, seq as i64],
        )?;
        Ok(())
    }

    pub fn reset_sync_state(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM sync_cursors; UPDATE blobs SET uploaded = 0;
             UPDATE clips SET dirty = 1; UPDATE snippets SET dirty = 1;",
        )?;
        Ok(())
    }
}

fn clip_from_row(r: &Row<'_>) -> rusqlite::Result<Clip> {
    let files: Option<String> = r.get(17)?;
    let image_hash: Option<String> = r.get(13)?;
    let image = match image_hash {
        Some(hash) => Some(ImageRef {
            hash,
            width: r.get::<_, Option<u32>>(14)?.unwrap_or(0),
            height: r.get::<_, Option<u32>>(15)?.unwrap_or(0),
            byte_size: r.get::<_, Option<i64>>(16)?.unwrap_or(0) as u64,
        }),
        None => None,
    };
    Ok(Clip {
        id: r.get(0)?,
        category: Category::from_db(r.get(1)?),
        created_at: r.get(2)?,
        last_used_at: r.get(3)?,
        use_count: r.get(4)?,
        pinned: r.get(5)?,
        title: r.get(6)?,
        text: r.get(7)?,
        html: r.get(8)?,
        preview: r.get(9)?,
        sensitive: r.get::<_, Option<i64>>(10)?.map(SensitiveKind::from_db),
        sensitive_hint: r.get(11)?,
        sealed: r.get(12)?,
        image,
        files: files.and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default(),
        source_app_id: r.get(18)?,
        source_app_name: r.get(19)?,
        content_hash: r.get(20)?,
        version: r.get(21)?,
        deleted: r.get(22)?,
    })
}

fn snippet_from_row(r: &Row<'_>) -> rusqlite::Result<Snippet> {
    Ok(Snippet {
        id: r.get(0)?,
        title: r.get(1)?,
        body: r.get(2)?,
        keyword: r.get(3)?,
        folder: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        use_count: r.get(7)?,
        version: r.get(8)?,
        deleted: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: &str, text: &str, at: Millis) -> Clip {
        Clip {
            id: id.into(),
            category: Category::Text,
            created_at: at,
            last_used_at: at,
            use_count: 1,
            pinned: false,
            title: None,
            text: Some(text.into()),
            html: None,
            preview: text.into(),
            sensitive: None,
            sensitive_hint: None,
            sealed: None,
            image: None,
            files: vec![],
            source_app_id: None,
            source_app_name: Some("Notes".into()),
            content_hash: Some(format!("h-{id}")),
            version: format!("{at:013}:00000:dev"),
            deleted: false,
        }
    }

    #[test]
    fn migrations_are_idempotent_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        Store::open(&path).unwrap().meta_set("k", "v").unwrap();
        let s = Store::open(&path).unwrap();
        assert_eq!(s.meta_get("k").unwrap().as_deref(), Some("v"));
    }

    #[test]
    fn search_substring_and_short_terms() {
        let s = Store::open_in_memory().unwrap();
        s.upsert_clip(&clip("a", "https://github.com/vovnit/copiera", 1), true).unwrap();
        s.upsert_clip(&clip("b", "Bonjour à tous", 2), true).unwrap();
        s.upsert_clip(&clip("c", "cargo build --release", 3), true).unwrap();
        let q = |t: &str| {
            s.query(&HistoryQuery { search: Some(t.into()), limit: 50, ..Default::default() })
                .unwrap()
                .into_iter()
                .map(|c| c.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(q("ithub"), vec!["a"]);
        assert_eq!(q("BONJOUR"), vec!["b"], "case-insensitive");
        assert_eq!(q("cargo rel"), vec!["c"], "AND of terms");
        assert_eq!(q("à"), vec!["b"], "short term fallback");
        assert_eq!(q("notes").len(), 3, "source app is searchable");
        assert!(q("\"weird").is_empty(), "quotes are escaped");
    }

    #[test]
    fn keyset_pagination_and_filters() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..25 {
            let mut c = clip(&format!("id{i:02}"), &format!("item {i}"), 1000 + i);
            c.pinned = i % 5 == 0;
            s.upsert_clip(&c, true).unwrap();
        }
        let mut q = HistoryQuery { limit: 10, ..Default::default() };
        let mut seen = vec![];
        loop {
            let page = s.query(&q).unwrap();
            if page.is_empty() {
                break;
            }
            let last = page.last().unwrap();
            q.after = Some(ClipCursor { last_used_at: last.last_used_at, id: last.id.clone() });
            seen.extend(page.into_iter().map(|c| c.id));
        }
        assert_eq!(seen.len(), 25);
        assert_eq!(seen[0], "id24", "most recent first");
        let pinned = s.query(&HistoryQuery { pinned_only: true, limit: 100, ..Default::default() }).unwrap();
        assert_eq!(pinned.len(), 5);
        assert_eq!(s.counts().unwrap().pinned, 5);
    }

    #[test]
    fn purges_and_tombstones() {
        let s = Store::open_in_memory().unwrap();
        for i in 0..10 {
            let mut c = clip(&format!("id{i}"), &format!("t{i}"), i);
            c.pinned = i == 0;
            s.upsert_clip(&c, false).unwrap();
        }
        assert_eq!(s.purge_unpinned_before(5).unwrap().count, 4, "pinned id0 survives");
        assert_eq!(s.purge_beyond_count(3).unwrap().count, 2);
        let left = s.query(&HistoryQuery { limit: 100, ..Default::default() }).unwrap();
        assert_eq!(left.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["id9", "id8", "id7", "id0"]);

        s.tombstone_clip("id9", "v2", 100, true).unwrap();
        let t = s.get_clip("id9").unwrap().unwrap();
        assert!(t.deleted && t.text.is_none() && t.content_hash.is_none());
        assert!(
            s.query(&HistoryQuery { search: Some("t9".into()), limit: 10, ..Default::default() }).unwrap().is_empty()
        );
    }

    #[test]
    fn content_hash_is_unique_among_live_items_only() {
        let s = Store::open_in_memory().unwrap();
        let a = clip("a", "x", 1);
        s.upsert_clip(&a, true).unwrap();
        let mut b = clip("b", "x", 2);
        b.content_hash = a.content_hash.clone();
        assert!(s.upsert_clip(&b, true).is_err());
        s.tombstone_clip("a", "v", 3, true).unwrap();
        s.upsert_clip(&b, true).unwrap();
        assert_eq!(s.find_live_by_hash("h-a").unwrap().unwrap().id, "b");
    }
}
