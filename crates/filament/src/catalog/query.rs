//! Searching the catalog: the overview its page opens with, and a page of filament cards that
//! match a search and filters. Catalog search finds a filament by brand, material, name and color
//! (ADR 0018).

use rusqlite::Connection;
use rusqlite::Row;
use rusqlite::ToSql;
use serde::Deserialize;
use serde::Serialize;

use super::Catalog;
use super::Drying;
use super::Family;
use super::Owned;
use super::Range;
use super::Temperatures;

/// Cards on a page unless the caller asks for another number.
pub const DEFAULT_LIMIT: usize = 48;
/// The most cards one page holds.
pub const MAX_LIMIT: usize = 200;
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
    /// Words that must each appear in the brand, name, material or a color's name.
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
    /// The first few colors' hexes.
    pub swatches: Vec<String>,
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
    pub fn overview(&self) -> Overview<'_> {
        let db = self.db();
        let count = |sql: &str| -> usize {
            db.query_row(sql, [], |row| row.get::<_, i64>(0))
                .map(|count| usize::try_from(count).unwrap_or(0))
                .expect("a catalog query")
        };
        let filament_count =
            count("select count(*) from filaments f join brands b on b.id = f.brand_id");
        let brand_count = count(
            "select count(*) from brands b where exists \
             (select 1 from filaments f where f.brand_id = b.id)",
        );
        let materials = facets(
            &db,
            "select coalesce(material, ''), coalesce(material, ''), count(*) from filaments f \
             join brands b on b.id = f.brand_id group by 1",
        );
        let brands = facets(
            &db,
            "select b.id, b.name, count(*) from filaments f join brands b on b.id = f.brand_id \
             group by b.id",
        );
        Overview {
            version: self.version(),
            attribution: self.attribution(),
            filament_count,
            brand_count,
            materials,
            brands,
            colors: Family::ALL,
        }
    }

    /// The filaments that match, by brand then name, with how many spools you own of each.
    pub fn search(&self, query: &Query, owned: &Owned) -> Page<'_> {
        let owned = serde_json::to_string(owned).expect("counts as JSON");
        let (filters, values) = filters(query);
        let mut params: Vec<&dyn ToSql> = vec![&owned];
        params.extend(values.iter().map(|value| value as &dyn ToSql));
        let matching = format!(
            "with {OWNED}, matching as ({MATCHING}{filters}) select * from matching where {}",
            if query.owned { "owned > 0" } else { "1" }
        );
        let offset = query.offset.unwrap_or(0);
        let limit = query.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
        let db = self.db();
        let total: i64 = db
            .query_row(
                &format!("select count(*) from ({matching})"),
                params.as_slice(),
                |row| row.get(0),
            )
            .expect("a catalog query");
        let page = format!(
            "select m.*, (select count(*) from colors c where c.filament_id = m.id) as color_count, \
               (select json_group_array(hex) from (select hex from colors c \
                where c.filament_id = m.id and hex is not null order by fold(name), id \
                limit {SWATCHES})) as swatches \
             from ({matching}) m order by fold(m.brand_name), fold(m.name), m.id \
             limit {limit} offset {offset}"
        );
        let mut statement = db.prepare(&page).expect("a catalog query");
        let filaments = statement
            .query_map(params.as_slice(), card)
            .and_then(Iterator::collect)
            .expect("a catalog query");
        Page {
            attribution: self.attribution(),
            total: usize::try_from(total).unwrap_or(0),
            offset,
            filaments,
        }
    }
}

/// The `and …` clauses a query's filters add, and the values they bind, numbered from `?2`.
fn filters(query: &Query) -> (String, Vec<String>) {
    let mut sql = String::new();
    let mut values: Vec<String> = Vec::new();
    // Binds a value and answers its number: `?1` is the owned counts.
    fn bind(values: &mut Vec<String>, value: String) -> usize {
        values.push(value);
        values.len() + 1
    }
    let words = query.q.iter().flat_map(|q| q.split_whitespace());
    for word in words {
        let at = bind(&mut values, word.to_lowercase());
        sql.push_str(&format!(
            " and (instr(fold(b.name || ' ' || f.name || ' ' || coalesce(f.material, '')), ?{at}) > 0 \
               or exists (select 1 from colors c where c.filament_id = f.id \
                          and instr(fold(c.name), ?{at}) > 0))"
        ));
    }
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
    (sql, values)
}

fn card(row: &Row) -> rusqlite::Result<Card> {
    let json = |column: &str| -> rusqlite::Result<Vec<String>> {
        let text: Option<String> = row.get(column)?;
        Ok(text
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default())
    };
    let diameters: Option<String> = row.get("diameters")?;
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
        diameters: diameters
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default(),
        color_count: count("color_count")?,
        swatches: json("swatches")?,
        nozzle: Range::of(row.get("nozzle_min")?, row.get("nozzle_max")?),
        bed: Range::of(row.get("bed_min")?, row.get("bed_max")?),
        drying: Drying::of(row.get("drying_temp")?, row.get("drying_hours")?),
        discontinued: row.get::<_, Option<i64>>("discontinued")?.unwrap_or(0) != 0,
        owned: count("owned")?,
    })
}

/// Choices for a filter from `(id, name, count)` rows, most filaments first, then by name.
fn facets(db: &Connection, sql: &str) -> Vec<Facet> {
    let mut statement = db.prepare(sql).expect("a catalog query");
    let mut facets: Vec<Facet> = statement
        .query_map([], |row| {
            Ok(Facet {
                id: row.get(0)?,
                name: row.get(1)?,
                count: usize::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
            })
        })
        .and_then(Iterator::collect)
        .expect("a catalog query");
    facets.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    facets
}
