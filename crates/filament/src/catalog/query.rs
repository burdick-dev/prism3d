//! Searching the catalog: the overview its page opens with, and a page of filament cards that
//! match a search and filters. Catalog search finds a filament by brand, material, name and color,
//! and by what its maker's sheet says it is made of (ADR 0018).

use rusqlite::Connection;
use rusqlite::Row;
use rusqlite::ToSql;
use serde::Deserialize;
use serde::Serialize;

use super::Catalog;
use super::CatalogLocale;
use super::Drying;
use super::Error;
use super::Family;
use super::Owned;
use super::Range;
use super::Temperatures;
use super::localized::LOCALIZED_NAME;
use super::read::json;

/// Cards on a page unless the caller asks for another number.
pub const DEFAULT_LIMIT: usize = 48;
/// The most cards one page holds.
pub const MAX_LIMIT: usize = 200;
/// The longest search, in characters.
pub const MAX_QUERY: usize = 200;
/// The most words a search may have. Each is a pass over every filament and color.
pub const MAX_WORDS: usize = 12;
/// Swatches a card shows before it says how many more colors there are.
pub const SWATCHES: usize = 8;

/// What the catalog page shows before any search: the counts in its header, the choices in
/// its filters, and the credit.
#[derive(Debug, Serialize)]
pub struct Overview<'a> {
    pub version: Option<&'a str>,
    pub attribution: Option<&'a str>,
    pub filament_count: usize,
    pub brand_count: usize,
    /// Most filaments first.
    pub materials: Vec<Facet>,
    /// Most filaments first.
    pub brands: Vec<Facet>,
    pub colors: [Family; 9],
}

/// One choice in a filter and how many filaments it has. For a material, `id` is its name.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Facet {
    pub id: String,
    pub name: String,
    pub count: usize,
}

/// A search and its filters. Every one given must match.
#[derive(Debug, Default, Deserialize)]
pub struct Query {
    /// Words that must each appear in the brand, name, material, what it is made of or a color's
    /// name.
    pub q: Option<String>,
    /// A material's name, in any case.
    pub material: Option<String>,
    /// A brand's id.
    pub brand: Option<String>,
    /// At least one color of this family.
    pub color: Option<Family>,
    /// At least one color with this trait, such as `silk`.
    #[serde(rename = "trait")]
    pub with_trait: Option<String>,
    /// Only what I own: filaments with at least one spool that is not archived.
    #[serde(default)]
    pub owned: bool,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct Page<'a> {
    pub attribution: Option<&'a str>,
    /// Matching filaments in all.
    pub total: usize,
    pub offset: usize,
    pub filaments: Vec<Card>,
}

/// A filament as the catalog's grid shows it.
#[derive(Debug, Serialize)]
pub struct Card {
    pub id: String,
    pub brand: String,
    pub name: String,
    pub material: String,
    pub diameters: Vec<f64>,
    pub color_count: usize,
    /// The first few colors' display swatches. A color with no known shade has a placeholder.
    pub swatches: Vec<Option<String>>,
    pub nozzle: Option<Temperatures>,
    pub bed: Option<Temperatures>,
    pub drying: Option<Drying>,
    pub discontinued: bool,
    /// Spools you own of any of its colors.
    pub owned: usize,
}

/// Spools owned of each color, from the JSON object bound as `?1`, by the color each id names.
const OWNED: &str = "owned (color_id, count) as ( \
       select coalesce((select color_id from color_aliases where alias = j.key), j.key), j.value \
       from json_each(?1) j)";

/// Every filament that can be shown, with how many spools are owned of it. Filters add to its
/// `where`.
const MATCHING: &str = "select f.*, b.name as brand_name, \
       coalesce((select sum(o.count) from owned o join colors c on c.id = o.color_id \
                 where c.filament_id = f.id), 0) as owned \
     from filaments f join brands b on b.id = f.brand_id where 1";

impl Catalog {
    pub fn overview(&self) -> Result<Overview<'_>, Error> {
        let db = self.db();
        let count = |sql: &str| -> Result<usize, Error> {
            let count: i64 = db.query_row(sql, [], |row| row.get(0))?;
            Ok(usize::try_from(count).unwrap_or(0))
        };
        let filament_count =
            count("select count(*) from filaments f join brands b on b.id = f.brand_id")?;
        let brand_count = count(
            "select count(*) from brands b where exists \
             (select 1 from filaments f where f.brand_id = b.id)",
        )?;
        let materials = facets(
            &db,
            "select coalesce(material, ''), coalesce(material, ''), count(*) from filaments f \
             join brands b on b.id = f.brand_id group by 1",
        )?;
        let brands = facets(
            &db,
            "select b.id, b.name, count(*) from filaments f join brands b on b.id = f.brand_id \
             group by b.id",
        )?;
        Ok(Overview {
            version: self.version(),
            attribution: self.attribution(),
            filament_count,
            brand_count,
            materials,
            brands,
            colors: Family::ALL,
        })
    }

    /// The filaments that match, by brand then name, with how many spools you own of each. A
    /// search longer than [`MAX_QUERY`] characters or with more than [`MAX_WORDS`] words is
    /// refused, never cut short.
    pub fn search(&self, query: &Query, owned: &Owned) -> Result<Page<'_>, Error> {
        self.search_for_locale(query, owned, None)
    }

    /// Catalog browse search also matches the name displayed for this locale. The canonical
    /// color name is always searched, and no other locale contributes names.
    pub fn search_for_locale(
        &self,
        query: &Query,
        owned: &Owned,
        locale: Option<&CatalogLocale>,
    ) -> Result<Page<'_>, Error> {
        let (filters, values) = filters(query, locale)?;
        let owned = serde_json::to_string(owned).unwrap_or_else(|_| "{}".into());
        let mut params: Vec<&dyn ToSql> = vec![&owned];
        params.extend(values.iter().map(|value| value as &dyn ToSql));
        let matching = format!(
            "with {OWNED}, matching as ({MATCHING}{filters}) select * from matching where {}",
            if query.owned { "owned > 0" } else { "1" }
        );
        let offset = query.offset.unwrap_or(0);
        let limit = query.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
        let db = self.db();
        let total: i64 = db.query_row(
            &format!("select count(*) from ({matching})"),
            params.as_slice(),
            |row| row.get(0),
        )?;
        let total = usize::try_from(total).unwrap_or(0);
        let mut page = Page {
            attribution: self.attribution(),
            total,
            offset,
            filaments: Vec::new(),
        };
        if offset >= total || limit == 0 {
            return Ok(page);
        }
        let sql = format!(
            "select m.*, (select count(*) from colors c where c.filament_id = m.id) as color_count, \
               (select json_group_array(shade) from ( \
                select coalesce(c.hex, json_extract(c.hexes, '$[0]'), ({approximate})) as shade \
                from colors c where c.filament_id = m.id order by fold(c.name), c.id \
                limit {SWATCHES})) as swatches \
             from ({matching}) m order by fold(m.brand_name), fold(m.name), m.id \
             limit {limit} offset {offset}",
            approximate = super::swatches::APPROXIMATE_SWATCH
        );
        let mut statement = db.prepare(&sql)?;
        page.filaments = statement
            .query_map(params.as_slice(), card)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(page)
    }
}

/// The words a search must each find, lower-cased. Refuses a search too long to answer cheaply.
fn words(query: &Query) -> Result<Vec<String>, Error> {
    let Some(q) = &query.q else {
        return Ok(Vec::new());
    };
    if q.chars().count() > MAX_QUERY {
        return Err(Error::Refused(format!(
            "Search for at most {MAX_QUERY} characters."
        )));
    }
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    if words.len() > MAX_WORDS {
        return Err(Error::Refused(format!(
            "Search for at most {MAX_WORDS} words."
        )));
    }
    Ok(words)
}

/// The `and …` clauses a query's filters add, and the values they bind, numbered from `?2`.
fn filters(query: &Query, locale: Option<&CatalogLocale>) -> Result<(String, Vec<String>), Error> {
    let mut values: Vec<String> = Vec::new();
    let mut sql = word_filter(&words(query)?, locale, &mut values);
    if let Some(material) = &query.material {
        let at = bind(&mut values, material.to_lowercase());
        sql.push_str(&format!(" and fold(f.material) = ?{at}"));
    }
    if let Some(brand) = &query.brand {
        let at = bind(&mut values, brand.clone());
        sql.push_str(&format!(" and f.brand_id = ?{at}"));
    }
    if let Some(family) = query.color {
        let at = bind(&mut values, family.id().to_string());
        sql.push_str(&format!(
            " and exists (select 1 from colors c, json_each(c.families) j \
               where c.filament_id = f.id and j.value = ?{at})"
        ));
    }
    if let Some(with_trait) = &query.with_trait {
        let at = bind(&mut values, with_trait.to_lowercase());
        sql.push_str(&format!(
            " and exists (select 1 from colors c, json_each(c.traits) j \
               where c.filament_id = f.id and fold(j.value) = ?{at})"
        ));
    }
    Ok((sql, values))
}

/// Binds a value and answers its number: `?1` is the owned counts.
fn bind(values: &mut Vec<String>, value: String) -> usize {
    values.push(value);
    values.len() + 1
}

/// Every search word must match a name or material. A support also reads as "support",
/// and a search for HIPS finds a support for ABS that its sheet says is made of HIPS.
fn word_filter(
    words: &[String],
    locale: Option<&CatalogLocale>,
    values: &mut Vec<String>,
) -> String {
    if words.is_empty() {
        return String::new();
    }
    let localized = if let Some(locale) = locale {
        values.push(locale.tag().to_owned()); // LOCALIZED_NAME binds the locale at ?2.
        format!(" or instr(fold(({LOCALIZED_NAME})), w.value) > 0")
    } else {
        String::new()
    };
    let at = bind(
        values,
        serde_json::to_string(words).unwrap_or_else(|_| "[]".into()),
    );
    format!(
        " and not exists (select 1 from json_each(?{at}) w where not ( \
           instr(fold(b.name || ' ' || f.name || ' ' || coalesce(f.material, '') || ' ' || coalesce(f.made_of, '') \
                      || iif(f.material like '%_-S', ' support', '')), w.value) > 0 \
           or exists (select 1 from colors c where c.filament_id = f.id \
                      and (instr(fold(c.name), w.value) > 0{localized}))))"
    )
}

fn card(row: &Row) -> rusqlite::Result<Card> {
    let count = |column: &str| -> rusqlite::Result<usize> {
        Ok(usize::try_from(row.get::<_, i64>(column)?).unwrap_or(0))
    };
    Ok(Card {
        id: row.get("id")?,
        brand: row.get("brand_name")?,
        name: row.get("name")?,
        material: row
            .get::<_, Option<String>>("material")?
            .unwrap_or_default(),
        diameters: json(row, "diameters")?,
        color_count: count("color_count")?,
        swatches: json(row, "swatches")?,
        nozzle: Range::of(row.get("nozzle_min")?, row.get("nozzle_max")?),
        bed: Range::of(row.get("bed_min")?, row.get("bed_max")?),
        drying: Drying::of(row.get("drying_temp")?, row.get("drying_hours")?),
        discontinued: row.get::<_, Option<i64>>("discontinued")?.unwrap_or(0) != 0,
        owned: count("owned")?,
    })
}

/// Choices for a filter from `(id, name, count)` rows, most filaments first, then by name.
fn facets(db: &Connection, sql: &str) -> rusqlite::Result<Vec<Facet>> {
    let mut statement = db.prepare(sql)?;
    let mut facets: Vec<Facet> = statement
        .query_map([], |row| {
            Ok(Facet {
                id: row.get(0)?,
                name: row.get(1)?,
                count: usize::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    facets.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    Ok(facets)
}
