//! Opening the catalog: `catalog.sqlite` read into memory, checked against the schema Prism3D was
//! built for, and closed to writes (ADR 0018).

use std::fmt;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::OpenFlags;
use rusqlite::backup::Backup;
use rusqlite::functions::FunctionFlags;
use serde::Deserialize;

use super::Catalog;
use super::Source;
use super::matching;

/// The catalog's file in the folder the image puts it in.
pub const CATALOG: &str = "catalog.sqlite";
/// The published manifest beside it, which names the catalog's version.
pub const MANIFEST: &str = "manifest.json";
/// The tables and indexes of `catalog.sqlite`, exactly as the catalog publishes them. A catalog
/// with any other schema is refused.
pub const SCHEMA: &str = include_str!("schema.sql");

/// A catalog that could not be opened, and why.
#[derive(Debug)]
pub struct Unreadable(String);

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unreadable {}

impl From<rusqlite::Error> for Unreadable {
    fn from(error: rusqlite::Error) -> Self {
        Self(error.to_string())
    }
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
}

impl Catalog {
    /// Opens the catalog in `folder`: `catalog.sqlite`, and its version from `manifest.json` beside
    /// it. `Ok(None)` when the folder has no `catalog.sqlite`.
    pub fn open(folder: &Path) -> Result<Option<Self>, Unreadable> {
        let path = folder.join(CATALOG);
        let unreadable =
            |error: &dyn fmt::Display| Unreadable(format!("{}: {error}", path.display()));
        match std::fs::metadata(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(unreadable(&error)),
        }
        let version = version(folder)?;
        let file = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|error| unreadable(&error))?;
        let mut db = Connection::open_in_memory()?;
        Backup::new(&file, &mut db)
            .and_then(|backup| backup.run_to_completion(i32::MAX, Duration::ZERO, None))
            .map_err(|error| unreadable(&error))?;
        Self::ready(db, version).map(Some)
    }

    /// A catalog with the published tables and no rows, for a service started without one.
    pub fn empty() -> Self {
        let db = Connection::open_in_memory().expect("an in-memory database");
        db.execute_batch(SCHEMA).expect("the catalog schema");
        Self::ready(db, None).expect("an empty catalog")
    }

    /// Checks the catalog, closes it to writes, and readies what its queries use.
    fn ready(db: Connection, version: Option<String>) -> Result<Self, Unreadable> {
        check_schema(&db)?;
        check_sources(&db)?;
        db.pragma_update(None, "query_only", true)?;
        functions(&db)?;
        let attribution = attribution(&db)?;
        Ok(Self {
            version,
            attribution,
            db: Mutex::new(db),
        })
    }

    /// The database, for one question at a time. Nothing is ever written to it, so a query that
    /// panicked leaves nothing half done and a poisoned lock is still safe to use.
    pub(super) fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The version `manifest.json` names, or `None` without one.
fn version(folder: &Path) -> Result<Option<String>, Unreadable> {
    let unreadable = |error: &dyn fmt::Display| Unreadable(format!("{MANIFEST}: {error}"));
    match std::fs::read(folder.join(MANIFEST)) {
        Ok(bytes) => serde_json::from_slice::<Manifest>(&bytes)
            .map(|manifest| Some(manifest.version))
            .map_err(|error| unreadable(&error)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unreadable(&error)),
    }
}

type Entry = (String, String, Option<String>);

/// Every table and index, as `(type, name, sql)`.
fn schema_of(db: &Connection) -> rusqlite::Result<Vec<Entry>> {
    let mut statement = db.prepare(
        "select type, name, sql from sqlite_master where name not like 'sqlite_%' \
         order by type, name",
    )?;
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect()
}

/// Refuses a catalog whose tables or indexes differ in any way from [`SCHEMA`], so a change to the
/// published schema stops the image build that bundles it, not a query later.
fn check_schema(db: &Connection) -> Result<(), Unreadable> {
    let expected = Connection::open_in_memory()?;
    expected.execute_batch(SCHEMA)?;
    let (want, have) = (schema_of(&expected)?, schema_of(db)?);
    if want == have {
        return Ok(());
    }
    let mut differs: Vec<&str> = want
        .iter()
        .filter(|entry| !have.contains(entry))
        .chain(have.iter().filter(|entry| !want.contains(entry)))
        .map(|(_, name, _)| name.as_str())
        .collect();
    differs.dedup();
    Err(Unreadable(format!(
        "the catalog's schema is not the one this Prism3D reads: {} differ",
        differs.join(", ")
    )))
}

/// Refuses a catalog that names a source Prism3D cannot show.
fn check_sources(db: &Connection) -> Result<(), Unreadable> {
    let mut statement = db.prepare("select id from sources order by id")?;
    let ids: Vec<String> = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let unknown: Vec<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| Source::from_id(id).is_none())
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    Err(Unreadable(format!(
        "the catalog names sources this Prism3D does not know: {}",
        unknown.join(", ")
    )))
}

/// The functions the queries use. `fold` lower-cases every letter, not only ASCII ones, as search
/// compares words. `brand_key`, `product_key` and `hex_distance` match a spool a printer describes
/// (#12). Registering them changes nothing in the catalog.
fn functions(db: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("fold", 1, flags, |ctx| {
        Ok(ctx
            .get::<Option<String>>(0)?
            .map(|text| text.to_lowercase()))
    })?;
    db.create_scalar_function("brand_key", 1, flags, |ctx| {
        Ok(ctx
            .get::<Option<String>>(0)?
            .map(|name| matching::brand_key(&name)))
    })?;
    db.create_scalar_function("product_key", 1, flags, |ctx| {
        Ok(ctx
            .get::<Option<String>>(0)?
            .map(|name| matching::product_key(&name)))
    })?;
    db.create_scalar_function("hex_distance", 2, flags, |ctx| {
        let (a, b) = (ctx.get::<Option<String>>(0)?, ctx.get::<Option<String>>(1)?);
        Ok(a.zip(b).and_then(|(a, b)| matching::distance(&a, &b)))
    })
}

/// The credit for every source the catalog holds data from: the Open Filament Database first, as
/// the catalog starts from it, then the others in the order they win. `None` without sources.
fn attribution(db: &Connection) -> rusqlite::Result<Option<String>> {
    let mut statement = db.prepare("select id, credit from sources")?;
    let mut credits: Vec<(Option<Source>, String)> = statement
        .query_map([], |row| {
            let id: String = row.get(0)?;
            Ok((Source::from_id(&id), row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    credits.sort_by_key(|(source, _)| match source {
        Some(Source::OpenFilamentDatabase) => (0, None),
        other => (1, *other),
    });
    let credits: Vec<String> = credits.into_iter().map(|(_, credit)| credit).collect();
    let list = match credits.as_slice() {
        [] => return Ok(None),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    Ok(Some(format!(
        "Catalog data from {list}. Each value names the catalog it came from. Wrong color or \
         setting? Correct it at that catalog."
    )))
}
