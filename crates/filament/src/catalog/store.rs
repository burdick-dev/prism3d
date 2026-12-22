//! Opening the catalog: `catalog.sqlite.gz` checked against the sha256 its `manifest.json` gives,
//! unpacked into memory, checked as [`super::checks`] says, and closed to writes (ADR 0018).

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fmt;
use std::io::ErrorKind;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use flate2::read::GzDecoder;
use rusqlite::Connection;
use rusqlite::MAIN_DB;
use rusqlite::functions::FunctionFlags;
use serde::Deserialize;
use sha2::Digest;
use sha2::Sha256;

use super::Catalog;
use super::Error;
use super::Source;
use super::checks;
use super::matching;

/// The catalog's file in the folder the image puts it in, as the catalog publishes it.
pub const CATALOG: &str = "catalog.sqlite.gz";
/// The published manifest beside it: the catalog's version and each file's sha256.
pub const MANIFEST: &str = "manifest.json";
/// The tables and indexes of `catalog.sqlite`, exactly as the catalog publishes them. A catalog
/// with any other schema is refused.
pub const SCHEMA: &str = include_str!("schema.sql");
/// The most an unpacked catalog may hold. The published one is about 20 MB.
const LARGEST: u64 = 1 << 30;

/// A catalog that could not be opened, and why.
#[derive(Debug)]
pub enum Unreadable {
    /// A file could not be read, unpacked or opened as a database. The words say which and why.
    File(String),
    /// The manifest gives no sha256 for the catalog's file.
    Unlisted,
    /// The catalog's file is not the one the manifest names.
    NotListedFile {
        /// The file's own sha256.
        actual: String,
        /// The sha256 the manifest gives.
        listed: String,
    },
    /// Tables or indexes differ from the published schema. These are their names.
    Schema(Vec<String>),
    /// The `sources` table names sources this Prism3D does not know.
    UnknownSources(Vec<String>),
    /// Rows this Prism3D cannot read.
    Rows {
        /// The table, or the table and column, at fault.
        place: String,
        /// What is wrong there.
        fault: String,
        /// The first few rows or values at fault.
        found: Vec<String>,
    },
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(why) => f.write_str(why),
            Self::Unlisted => write!(f, "{MANIFEST} lists no sha256 for {CATALOG}"),
            Self::NotListedFile { actual, listed } => write!(
                f,
                "{CATALOG} is not the file {MANIFEST} names: its sha256 is {actual}, not {listed}"
            ),
            Self::Schema(differ) => write!(
                f,
                "the catalog's schema is not the one this Prism3D reads: {} differ",
                differ.join(", ")
            ),
            Self::UnknownSources(unknown) => write!(
                f,
                "the catalog names sources this Prism3D does not know: {}",
                unknown.join(", ")
            ),
            Self::Rows {
                place,
                fault,
                found,
            } => write!(f, "{place} {fault}: {}", found.join(", ")),
        }
    }
}

impl std::error::Error for Unreadable {}

impl From<rusqlite::Error> for Unreadable {
    fn from(error: rusqlite::Error) -> Self {
        Self::File(error.to_string())
    }
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    files: BTreeMap<String, String>,
}

impl Catalog {
    /// Opens the catalog in `folder`: `catalog.sqlite.gz`, whose sha256 must be the one
    /// `manifest.json` beside it gives, so the two always come from the same catalog version.
    /// `Ok(None)` when the folder has no `catalog.sqlite.gz`.
    pub fn open(folder: &Path) -> Result<Option<Self>, Unreadable> {
        let path = folder.join(CATALOG);
        let packed = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(Unreadable::File(format!("{}: {error}", path.display()))),
        };
        let manifest = manifest(folder)?;
        let listed = manifest.files.get(CATALOG).ok_or(Unreadable::Unlisted)?;
        let actual = hex(&Sha256::digest(&packed));
        if !listed.eq_ignore_ascii_case(&actual) {
            return Err(Unreadable::NotListedFile {
                actual,
                listed: listed.clone(),
            });
        }
        let mut plain = Vec::new();
        GzDecoder::new(packed.as_slice())
            .take(LARGEST + 1)
            .read_to_end(&mut plain)
            .map_err(|error| Unreadable::File(format!("{CATALOG}: {error}")))?;
        if plain.len() as u64 > LARGEST {
            return Err(Unreadable::File(format!(
                "{CATALOG} unpacks to more than 1 GiB"
            )));
        }
        let mut db = Connection::open_in_memory()?;
        db.deserialize_read_exact(MAIN_DB, plain.as_slice(), plain.len(), true)
            .map_err(|error| Unreadable::File(format!("{CATALOG}: {error}")))?;
        Self::ready(db, Some(manifest.version)).map(Some)
    }

    /// A catalog with the published tables and no rows, for a service started without one.
    pub fn empty() -> Self {
        let db = Connection::open_in_memory().expect("an in-memory database");
        db.execute_batch(SCHEMA).expect("the catalog schema");
        Self::ready(db, None).expect("an empty catalog")
    }

    /// Checks the catalog, closes it to writes, and readies what its queries use.
    fn ready(db: Connection, version: Option<String>) -> Result<Self, Unreadable> {
        checks::all(&db)?;
        db.pragma_update(None, "query_only", true)?;
        functions(&db)?;
        let attribution = attribution(&db)?;
        Ok(Self {
            version,
            attribution,
            db: Mutex::new(db),
        })
    }

    /// Refuses a catalog with an erratum the filament page could not read. Opening a catalog does
    /// not, so a running service skips such an erratum; the image build's check calls this, so an
    /// image never carries one.
    pub fn check_errata(&self) -> Result<(), Unreadable> {
        checks::errata_columns(&self.db())
    }

    /// The database, for one question at a time. Nothing is ever written to it, so a query that
    /// failed part way leaves nothing half done and a poisoned lock is still safe to use.
    pub(super) fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Catalog {
    /// The credit for `sources` alone, for a spool's copy of the values they gave. `None` when the
    /// catalog lists none of them.
    pub fn credit(&self, sources: &BTreeSet<Source>) -> Result<Option<String>, Error> {
        let keep = |source: Option<Source>| source.is_some_and(|source| sources.contains(&source));
        Ok(credit(&self.db(), keep)?)
    }
}

/// The manifest beside the catalog. A catalog without one is refused: nothing else ties it to a
/// version.
fn manifest(folder: &Path) -> Result<Manifest, Unreadable> {
    let unreadable = |error: &dyn fmt::Display| Unreadable::File(format!("{MANIFEST}: {error}"));
    let bytes = std::fs::read(folder.join(MANIFEST)).map_err(|error| unreadable(&error))?;
    serde_json::from_slice(&bytes).map_err(|error| unreadable(&error))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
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
    credit(db, |_| true)
}

/// The credit for the sources `keep` keeps, in the order [`attribution`] gives them. `None` when it
/// keeps none.
pub(super) fn credit(
    db: &Connection,
    keep: impl Fn(Option<Source>) -> bool,
) -> rusqlite::Result<Option<String>> {
    let mut statement = db.prepare("select id, credit from sources")?;
    let mut credits: Vec<(Option<Source>, String)> = statement
        .query_map([], |row| {
            let id: String = row.get(0)?;
            Ok((Source::from_id(&id), row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(source, _)| keep(*source))
        .collect();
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
