use crate::contracts::{
    Change, Content, EventChange, EventContent, EventOperation, History, Message, Operation,
    Snapshot,
};
use announcement_feed::{parse, stamp, AnnouncementFeed};
use jiff::tz::TimeZone;
use jiff::Timestamp;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub enum Error {
    Conflict,
    Invalid(String),
    Unavailable,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Unavailable
    }
}

pub struct Store {
    db: Connection,
    export: PathBuf,
    _lock: fs::File,
}

fn encode<T: serde::Serialize>(value: &T) -> Result<String, Error> {
    Ok(serde_json::to_string(value)?)
}
fn decode<T: serde::de::DeserializeOwned>(value: String) -> Result<T, Error> {
    Ok(serde_json::from_str(&value)?)
}
pub(crate) fn utc(now: i64) -> Result<String, Error> {
    Timestamp::from_second(now)
        .map(|v| v.to_string())
        .map_err(|_| Error::Invalid("Date is outside the supported range.".into()))
}

impl Store {
    /// Creates publication state from `seed` on first use; an existing database ignores it.
    pub fn open(path: &Path, export: PathBuf, seed: &str) -> anyhow::Result<Self> {
        Self::open_with(path, export, Some(seed))
    }

    /// Opens existing publication state, so the seed file is only needed once.
    pub fn resume(path: &Path, export: PathBuf) -> anyhow::Result<Self> {
        Self::open_with(path, export, None)
    }

    fn open_with(path: &Path, export: PathBuf, seed: Option<&str>) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(path.with_extension("lock"))?;
        // One process owns publication state and its atomic export at a time.
        lock.try_lock()?;
        // Losing the publication database must not silently erase the live feed.
        if !path.exists() && export.exists() {
            anyhow::bail!("existing feed requires database restoration before startup");
        }
        if !path.exists() && seed.is_none() {
            anyhow::bail!("publication database is missing; start with a seed feed");
        }
        if !path.exists() {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options.open(path)?;
        }
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS state (id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL, feed_revision INTEGER NOT NULL, exported_revision INTEGER NOT NULL, feed TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS messages (id TEXT PRIMARY KEY, draft TEXT NOT NULL, published TEXT, ever_published INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS history (revision INTEGER PRIMARY KEY, actor TEXT NOT NULL, at TEXT NOT NULL, operation TEXT NOT NULL, message_id TEXT, content TEXT);
            CREATE TABLE IF NOT EXISTS requests (request_id TEXT NOT NULL, actor TEXT NOT NULL, digest TEXT NOT NULL, message_id TEXT NOT NULL, PRIMARY KEY(request_id, actor));
            CREATE TABLE IF NOT EXISTS job_requests (id INTEGER PRIMARY KEY, job TEXT NOT NULL, actor TEXT NOT NULL, at INTEGER NOT NULL);")?;
        let mut store = Self {
            db,
            export,
            _lock: lock,
        };
        let existing: bool = store
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM state)", [], |r| r.get(0))?;
        if !existing {
            let seed = seed.ok_or_else(|| {
                anyhow::anyhow!("publication database has no state; start with a seed feed")
            })?;
            let seed = parse(seed).ok_or_else(|| anyhow::anyhow!("invalid seed feed"))?;
            let tx = store.db.transaction()?;
            tx.execute(
                "INSERT INTO state VALUES (1,0,0,-1,?1)",
                [serde_json::to_string(&seed)?],
            )?;
            for message in seed.messages {
                let content = Content {
                    title: message.title,
                    body: message.body,
                    source_url: message.source_url,
                    starts_at: message.starts_at,
                    ends_at: message.ends_at,
                };
                let raw = serde_json::to_string(&content)?;
                tx.execute(
                    "INSERT INTO messages VALUES (?1,?2,?2,1)",
                    params![message.id, raw],
                )?;
            }
            tx.commit()?;
        }
        if store.export.exists() {
            let disk = fs::read_to_string(&store.export)?;
            let disk =
                parse(&disk).ok_or_else(|| anyhow::anyhow!("invalid existing public feed"))?;
            let stored: String = store
                .db
                .query_row("SELECT feed FROM state", [], |r| r.get(0))?;
            let stored = parse(&stored).ok_or_else(|| anyhow::anyhow!("invalid stored feed"))?;
            if disk.updated_at > stored.updated_at
                || (disk.updated_at == stored.updated_at
                    && serde_json::to_value(&disk)? != serde_json::to_value(&stored)?)
            {
                anyhow::bail!("public feed is ahead of or conflicts with database; restore publication state before startup");
            }
        }
        // Restart also repairs a missing export, even if the database says it was written.
        store
            .export_current()
            .map_err(|_| anyhow::anyhow!("initial feed export unavailable"))?;
        Ok(store)
    }

    pub fn snapshot(&self) -> Result<Snapshot, Error> {
        let (revision, feed_revision, exported_revision, raw): (i64, i64, i64, String) =
            self.db.query_row(
                "SELECT revision,feed_revision,exported_revision,feed FROM state",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
        let mut stmt = self.db.prepare(
            "SELECT id,draft,published,ever_published FROM messages ORDER BY rowid DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, bool>(3)?,
            ))
        })?;
        let mut messages = Vec::new();
        for row in rows {
            let (id, draft, published, ever_published) = row?;
            messages.push(Message {
                id,
                draft: decode(draft)?,
                published: published.map(decode).transpose()?,
                ever_published,
            });
        }
        let mut stmt = self.db.prepare("SELECT revision,actor,at,operation,message_id,content FROM history ORDER BY revision DESC LIMIT 100")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut history = Vec::new();
        for row in rows {
            let (revision, actor, at, operation, id, content) = row?;
            let is_event = operation.starts_with("event-");
            history.push(History {
                revision,
                actor,
                at,
                operation,
                id,
                content: content
                    .clone()
                    .filter(|_| !is_event)
                    .map(decode)
                    .transpose()?,
                event: content.filter(|_| is_event).map(decode).transpose()?,
            });
        }
        Ok(Snapshot {
            revision,
            feed_revision,
            exported_revision,
            feed: decode(raw)?,
            messages,
            history,
        })
    }

    /// Records who asked the box to run a job, so the dashboard can show it and pace repeats.
    pub fn record_job_request(&self, job: &str, actor: &str, now: i64) -> Result<(), Error> {
        self.db.execute(
            "INSERT INTO job_requests (job, actor, at) VALUES (?1, ?2, ?3)",
            params![job, actor, now],
        )?;
        Ok(())
    }

    /// The newest request for each job, as (job, actor, unix seconds).
    pub fn latest_job_requests(&self) -> Result<Vec<(String, String, i64)>, Error> {
        let mut stmt = self.db.prepare(
            "SELECT job, actor, at FROM job_requests WHERE id IN (SELECT MAX(id) FROM job_requests GROUP BY job)",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn apply(&mut self, change: &Change, actor: &str, now: i64) -> Result<Snapshot, Error> {
        check_request_id(&change.request_id)?;
        let digest = request_digest(&encode(change)?);
        let tx = self.db.transaction()?;
        let old: Option<String> = tx
            .query_row(
                "SELECT digest FROM requests WHERE request_id=?1 AND actor=?2",
                params![change.request_id, actor],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(old) = old {
            if old != digest {
                return Err(Error::Conflict);
            }
            drop(tx);
            let _ = self.retry_export();
            return self.snapshot();
        }
        let (revision, raw): (i64, String) =
            tx.query_row("SELECT revision,feed FROM state", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if change.expected_revision != revision {
            return Err(Error::Conflict);
        }
        let revision = revision.checked_add(1).ok_or(Error::Unavailable)?;
        let mut feed: AnnouncementFeed = decode(raw)?;
        let id = match &change.id {
            Some(id) => id.clone(),
            None if matches!(change.operation, Operation::Save) => tx.query_row(
                "SELECT 'announcement-' || lower(hex(randomblob(16)))",
                [],
                |r| r.get(0),
            )?,
            None => return Err(Error::Invalid("Save a draft first.".into())),
        };
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)",
            [&id],
            |r| r.get(0),
        )?;
        if change.id.is_some() && !exists {
            return Err(Error::Invalid("Announcement no longer exists.".into()));
        }
        let at = utc(now)?;
        let operation;
        let saved_content;
        match change.operation {
            Operation::Save => {
                let content = change
                    .content
                    .as_ref()
                    .ok_or_else(|| Error::Invalid("Draft content is missing.".into()))?;
                let draft_feed = AnnouncementFeed {
                    version: 1,
                    updated_at: at.clone(),
                    messages: vec![content.message(&id)],
                    events: None,
                };
                if parse(&encode(&draft_feed)?).is_none() {
                    return Err(Error::Invalid("Check the text, source and dates. The window must be between 1 second and 31 days.".into()));
                }
                let raw = encode(content)?;
                tx.execute("INSERT INTO messages VALUES (?1,?2,NULL,0) ON CONFLICT(id) DO UPDATE SET draft=excluded.draft", params![id,raw])?;
                saved_content = Some(content.clone());
                operation = "save";
            }
            Operation::Publish => {
                if change.content.is_some() {
                    return Err(Error::Invalid("Save changes before publishing.".into()));
                }
                let raw: String =
                    tx.query_row("SELECT draft FROM messages WHERE id=?1", [&id], |r| {
                        r.get(0)
                    })?;
                let content: Content = decode(raw.clone())?;
                if stamp(&content.ends_at).is_none_or(|end| end <= now) {
                    return Err(Error::Invalid(
                        "The announcement has already ended. Set a future expiry.".into(),
                    ));
                }
                tx.execute(
                    "UPDATE messages SET published=?1,ever_published=1 WHERE id=?2",
                    params![raw, id],
                )?;
                saved_content = Some(content);
                operation = "publish";
            }
            Operation::Withdraw => {
                if change.content.is_some() {
                    return Err(Error::Invalid("Withdrawal cannot change content.".into()));
                }
                let published: Option<String> =
                    tx.query_row("SELECT published FROM messages WHERE id=?1", [&id], |r| {
                        r.get(0)
                    })?;
                let published = published
                    .ok_or_else(|| Error::Invalid("This announcement is not published.".into()))?;
                saved_content = Some(decode(published)?);
                tx.execute("UPDATE messages SET published=NULL WHERE id=?1", [&id])?;
                operation = "withdraw";
            }
        }
        if !matches!(change.operation, Operation::Save) {
            let previous = stamp(&feed.updated_at).ok_or(Error::Unavailable)?;
            feed.updated_at = utc(now.max(previous.checked_add(1).ok_or(Error::Unavailable)?))?;
            let mut stmt = tx.prepare(
                "SELECT id,published FROM messages WHERE published IS NOT NULL ORDER BY rowid",
            )?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            feed.messages.clear();
            for row in rows {
                let (id, raw) = row?;
                let content: Content = decode(raw)?;
                if stamp(&content.ends_at).is_some_and(|end| end > now) {
                    feed.messages.push(content.message(&id));
                }
            }
            prune_events(&mut feed, now);
            let raw = encode(&feed)?;
            if parse(&raw).is_none() {
                return Err(Error::Invalid(
                    "The resulting feed exceeds its message or size limit.".into(),
                ));
            }
            tx.execute(
                "UPDATE state SET feed=?1,feed_revision=?2 WHERE id=1",
                params![raw, revision],
            )?;
        }
        tx.execute("UPDATE state SET revision=?1 WHERE id=1", [revision])?;
        tx.execute(
            "INSERT INTO history VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                revision,
                actor,
                at,
                operation,
                id,
                saved_content.as_ref().map(encode).transpose()?
            ],
        )?;
        tx.execute(
            "INSERT INTO requests VALUES (?1,?2,?3,?4)",
            params![change.request_id, actor, digest, id],
        )?;
        tx.commit()?;
        let _ = self.retry_export();
        self.snapshot()
    }

    /// Publishes or removes an official event. Events have no drafts: the
    /// dashboard reviews the exact entry before sending it, and each change is
    /// a new feed revision with history, like a message publication.
    pub fn apply_event(
        &mut self,
        change: &EventChange,
        actor: &str,
        now: i64,
    ) -> Result<Snapshot, Error> {
        check_request_id(&change.request_id)?;
        let digest = request_digest(&encode(change)?);
        let tx = self.db.transaction()?;
        let old: Option<String> = tx
            .query_row(
                "SELECT digest FROM requests WHERE request_id=?1 AND actor=?2",
                params![change.request_id, actor],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(old) = old {
            if old != digest {
                return Err(Error::Conflict);
            }
            drop(tx);
            let _ = self.retry_export();
            return self.snapshot();
        }
        let (revision, raw): (i64, String) =
            tx.query_row("SELECT revision,feed FROM state", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if change.expected_revision != revision {
            return Err(Error::Conflict);
        }
        let revision = revision.checked_add(1).ok_or(Error::Unavailable)?;
        let mut feed: AnnouncementFeed = decode(raw)?;
        let mut events = feed.events.take().unwrap_or_default();
        let (id, operation, content) = match change.operation {
            EventOperation::Publish => {
                let content = change
                    .event
                    .as_ref()
                    .ok_or_else(|| Error::Invalid("Event details are missing.".into()))?;
                let last = content.ends_at.as_deref().unwrap_or(&content.starts_at);
                if stamp(last).is_none_or(|last| last <= now) {
                    return Err(Error::Invalid(
                        "This date has already passed. Enter an upcoming event.".into(),
                    ));
                }
                let id = match &change.id {
                    Some(id) if events.iter().any(|event| &event.id == id) => id.clone(),
                    Some(_) => return Err(Error::Invalid("Event no longer exists.".into())),
                    None => {
                        tx.query_row("SELECT 'event-' || lower(hex(randomblob(12)))", [], |r| {
                            r.get(0)
                        })?
                    }
                };
                let event = content.event(&id);
                match events.iter_mut().find(|existing| existing.id == id) {
                    Some(existing) => *existing = event,
                    None => events.push(event),
                }
                (id, "event-publish", content.clone())
            }
            EventOperation::Remove => {
                if change.event.is_some() {
                    return Err(Error::Invalid("Removal cannot change details.".into()));
                }
                let id = change
                    .id
                    .clone()
                    .ok_or_else(|| Error::Invalid("Choose an event to remove.".into()))?;
                let position = events
                    .iter()
                    .position(|event| event.id == id)
                    .ok_or_else(|| Error::Invalid("Event no longer exists.".into()))?;
                let removed = events.remove(position);
                let content = EventContent {
                    kind: removed.kind,
                    title: removed.title,
                    starts_at: removed.starts_at,
                    ends_at: removed.ends_at,
                    source_url: removed.source_url,
                    note: removed.note,
                };
                (id, "event-remove", content)
            }
        };
        events.sort_by(|a, b| a.starts_at.cmp(&b.starts_at).then_with(|| a.id.cmp(&b.id)));
        feed.events = Some(events);
        prune_events(&mut feed, now);
        let previous = stamp(&feed.updated_at).ok_or(Error::Unavailable)?;
        feed.updated_at = utc(now.max(previous.checked_add(1).ok_or(Error::Unavailable)?))?;
        let raw = encode(&feed)?;
        if parse(&raw).is_none() {
            return Err(Error::Invalid(
                "Check the kind, title, source and dates. Events last at most 120 days, notes at most 280 characters, and the feed holds 30 events.".into(),
            ));
        }
        let at = utc(now)?;
        tx.execute(
            "UPDATE state SET feed=?1,feed_revision=?2,revision=?2 WHERE id=1",
            params![raw, revision],
        )?;
        tx.execute(
            "INSERT INTO history VALUES (?1,?2,?3,?4,?5,?6)",
            params![revision, actor, at, operation, id, encode(&content)?],
        )?;
        tx.execute(
            "INSERT INTO requests VALUES (?1,?2,?3,?4)",
            params![change.request_id, actor, digest, id],
        )?;
        tx.commit()?;
        let _ = self.retry_export();
        self.snapshot()
    }

    /// The announcement a completed request created or changed, including on a retried request.
    pub fn request_message(&self, request_id: &str, actor: &str) -> Result<Option<String>, Error> {
        Ok(self
            .db
            .query_row(
                "SELECT message_id FROM requests WHERE request_id=?1 AND actor=?2",
                params![request_id, actor],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn retry_export(&mut self) -> Result<(), Error> {
        let pending: bool = self.db.query_row(
            "SELECT feed_revision != exported_revision FROM state",
            [],
            |r| r.get(0),
        )?;
        if pending {
            self.export_current()?;
        }
        Ok(())
    }

    fn export_current(&mut self) -> Result<(), Error> {
        let (revision, raw): (i64, String) =
            self.db
                .query_row("SELECT feed_revision,feed FROM state", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        if parse(&raw).is_none() {
            return Err(Error::Unavailable);
        }
        let parent = self.export.parent().ok_or(Error::Unavailable)?;
        fs::create_dir_all(parent).map_err(|_| Error::Unavailable)?;
        let temp = parent.join(".announcements.tmp");
        let _ = fs::remove_file(&temp);
        let result = (|| -> std::io::Result<()> {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o644);
            }
            let mut file = options.open(&temp)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                // The service's private umask must not hide the public export from Caddy.
                file.set_permissions(fs::Permissions::from_mode(0o644))?;
            }
            file.write_all(raw.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temp, &self.export)?;
            #[cfg(unix)]
            {
                fs::File::open(parent)?.sync_all()?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
            return Err(Error::Unavailable);
        }
        self.db.execute(
            "UPDATE state SET exported_revision=?1 WHERE id=1",
            [revision],
        )?;
        Ok(())
    }
}

fn check_request_id(id: &str) -> Result<(), Error> {
    if id.len() < 16 || id.len() > 80 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(Error::Invalid("Invalid request ID.".into()));
    }
    Ok(())
}

/// Finished events stay a week, so a just-ended stream is still on the
/// calendar, then drop out to keep the feed within its size limit.
const EVENT_RETENTION: i64 = 7 * 86_400;

fn prune_events(feed: &mut AnnouncementFeed, now: i64) {
    if let Some(events) = &mut feed.events {
        events.retain(|event| {
            stamp(event.ends_at.as_deref().unwrap_or(&event.starts_at))
                .is_some_and(|last| last >= now - EVENT_RETENTION)
        });
    }
}

pub fn now() -> i64 {
    Timestamp::now().as_second()
}

pub fn backup_file(path: &Path, destination: &Path) -> anyhow::Result<()> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if destination.exists() {
        anyhow::bail!("backup destination already exists");
    }
    // An interrupted VACUUM leaves only this name behind, never a complete-looking backup.
    let partial = partial_path(destination);
    let _ = fs::remove_file(&partial);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    drop(options.open(&partial)?);
    let result = db
        .execute("VACUUM INTO ?1", [partial.to_string_lossy().as_ref()])
        .map_err(anyhow::Error::from)
        .and_then(|_| {
            fs::File::open(&partial)?.sync_all()?;
            verify_backup(&partial)
        });
    if let Err(error) = result {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    fs::rename(&partial, destination)?;
    #[cfg(unix)]
    if let Some(parent) = destination.parent() {
        fs::File::open(parent)?.sync_all()?;
    }
    Ok(())
}

fn partial_path(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_owned();
    name.push(".partial");
    PathBuf::from(name)
}

fn verify_backup(path: &Path) -> anyhow::Result<()> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let check: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if check != "ok" {
        anyhow::bail!("backup failed its integrity check: {check}");
    }
    let stored: String = db.query_row("SELECT feed FROM state", [], |r| r.get(0))?;
    parse(&stored).ok_or_else(|| anyhow::anyhow!("backup holds no valid publication state"))?;
    Ok(())
}

/// Writes a timestamped snapshot into `dir`, then keeps only the newest `keep`
/// snapshots of this naming scheme there; anything else in the directory is left alone.
pub fn snapshot(path: &Path, dir: &Path, now: i64, keep: usize) -> anyhow::Result<PathBuf> {
    if keep == 0 {
        anyhow::bail!("keep at least one snapshot");
    }
    let stamp = Timestamp::from_second(now)
        .map_err(|_| anyhow::anyhow!("snapshot time is out of range"))?
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string();
    let destination = dir.join(format!("announcements-{stamp}.sqlite"));
    backup_file(path, &destination)?;
    // Partials from interrupted runs are never snapshots; clear them once one succeeds.
    for entry in fs::read_dir(dir)?.filter_map(Result::ok) {
        let name = entry.file_name();
        if name
            .to_str()
            .and_then(|name| name.strip_suffix(".partial"))
            .is_some_and(snapshot_name)
        {
            fs::remove_file(entry.path())?;
        }
    }
    let mut snapshots: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(snapshot_name)
        })
        .collect();
    // The fixed-width UTC stamp makes name order chronological order.
    snapshots.sort();
    let excess = snapshots.len().saturating_sub(keep);
    for old in snapshots.iter().take(excess) {
        fs::remove_file(old)?;
    }
    Ok(destination)
}

/// The time of the newest snapshot in `dir`, read from its name.
pub fn latest_snapshot(dir: &Path) -> std::io::Result<(Option<i64>, usize)> {
    let mut stamps: Vec<i64> = fs::read_dir(dir)?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| snapshot_name(name))
        .filter_map(|name| {
            let stamp = name
                .strip_prefix("announcements-")?
                .strip_suffix(".sqlite")?
                .to_owned();
            jiff::civil::DateTime::strptime("%Y%m%dT%H%M%SZ", &stamp)
                .ok()?
                .to_zoned_datetime(TimeZone::UTC)
                .ok()
                .map(|time| time.timestamp().as_second())
        })
        .collect();
    stamps.sort_unstable();
    Ok((stamps.last().copied(), stamps.len()))
}

fn snapshot_name(name: &str) -> bool {
    name.strip_prefix("announcements-")
        .and_then(|rest| rest.strip_suffix(".sqlite"))
        .is_some_and(|stamp| {
            stamp.len() == 16
                && stamp.bytes().enumerate().all(|(i, b)| match i {
                    8 => b == b'T',
                    15 => b == b'Z',
                    _ => b.is_ascii_digit(),
                })
        })
}

/// Lowercase hex SHA-256 of a request's canonical text, as stored in
/// `requests.digest`. Spelled out because the digest type no longer formats
/// as hex itself.
fn request_digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn recover_publication(path: &Path, export: &Path) -> anyhow::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let lock = options.open(path.with_extension("lock"))?;
    lock.try_lock()?;
    let mut db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let disk = parse(&fs::read_to_string(export)?)
        .ok_or_else(|| anyhow::anyhow!("invalid public feed"))?;
    let tx = db.transaction()?;
    let (revision, raw): (i64, String) =
        tx.query_row("SELECT revision,feed FROM state", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let mut feed = parse(&raw).ok_or_else(|| anyhow::anyhow!("invalid saved publication"))?;
    let previous = stamp(&feed.updated_at)
        .zip(stamp(&disk.updated_at))
        .map(|(a, b)| a.max(b))
        .ok_or_else(|| anyhow::anyhow!("invalid publication time"))?;
    let next = previous
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("publication time overflow"))?;
    feed.updated_at =
        utc(now().max(next)).map_err(|_| anyhow::anyhow!("publication date unavailable"))?;
    let revision = revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("revision overflow"))?;
    let raw = serde_json::to_string(&feed)?;
    if parse(&raw).is_none() {
        anyhow::bail!("restored publication is invalid");
    }
    tx.execute(
        "UPDATE state SET revision=?1,feed_revision=?1,exported_revision=-1,feed=?2 WHERE id=1",
        params![revision, raw],
    )?;
    tx.execute(
        "INSERT INTO history VALUES (?1,'host recovery',?2,'recover',NULL,NULL)",
        params![revision, feed.updated_at],
    )?;
    tx.commit()?;
    Ok(())
}
