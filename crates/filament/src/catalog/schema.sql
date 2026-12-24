-- The tables and indexes of catalog.sqlite as burdick-dev/prism3d-filament-catalog publishes it, as
-- application/vnd.burdick-dev.filament-catalog.v10 (ADR 0018), copied from one written at its
-- commit 8a92e0e (catalog 21). The filament service refuses a catalog whose
-- schema differs in any way, and the image build checks the catalog it bundles. To take a new
-- schema, replace this file with `sqlite3 catalog.sqlite .schema` and update
-- crates/test-support/catalog.sql to match.
CREATE TABLE brands(id text primary key, name text not null, origin text, missing_since text);
CREATE TABLE checks(source text primary key, checked_at text not null);
CREATE TABLE color_aliases( alias text not null, color_id text not null, source text not null, missing_since text, primary key(alias));
CREATE TABLE color_names( color_id text not null, locale text not null, name text not null, provenance text not null, url text, primary key(color_id, locale));
CREATE TABLE color_swatches( color_id text not null, hex text not null, primary key(color_id));
CREATE TABLE colors( id text primary key, filament_id text not null, name text, hex text, missing_since text, origin text, hexes text, families text, transmission_distance real, lab_l real, lab_a real, lab_b real, ral text, pantone text, traits text, discontinued integer, sources text);
CREATE TABLE errata( filament_id text not null, position integer not null, source text not null, url text not null, property text, direction text, value real, plus_minus real, unit text, quote text, reason text not null, kind text not null, primary key(filament_id, position));
CREATE TABLE filaments( id text primary key, brand_id text not null, name text not null, material text, origin text, diameters text, diameter_tolerance real, density real, nozzle_min real, nozzle_max real, bed_min real, bed_max real, chamber_min real, chamber_max real, drying_temp real, drying_hours real, fan_min real, fan_max real, max_flow real, print_speed_min real, print_speed_max real, enclosure text, min_nozzle real, shore_scale text, shore_value real, data_sheet_url text, safety_sheet_url text, discontinued integer, sources text, missing_since text, type_id text, made_of text);
CREATE TABLE measurements( filament_id text not null, position integer not null, property text not null, direction text, value real, plus_minus real, unit text not null, standard text, source text not null, low real, high real, approximate integer not null default 0, made text, primary key(filament_id, position));
CREATE TABLE sheet_reads( filament_id text not null, sha256 text not null, url text not null, record text not null, primary key(filament_id, sha256));
CREATE TABLE sizes( color_id text not null, diameter real not null, refill integer not null, weight real not null, empty_spool_weight real, barcode text, sku text, spool_outer_diameter real, spool_width real, spool_hole_diameter real, sources text, missing_since text, primary key(color_id, diameter, refill, weight));
CREATE TABLE sources( id text not null, name text not null, license text not null, url text not null, credit text not null, primary key(id));
CREATE TABLE store_links( color_id text not null, diameter real not null, refill integer not null, weight real not null, store text not null, url text not null, product_id text, source text not null, primary key(color_id, diameter, refill, weight, store));
CREATE TABLE type_values( type_id text not null, property text not null, low real, high real, usual_low real, usual_high real, from_type text not null, source text not null, url text, count integer, level text, primary key(type_id, property));
CREATE TABLE types( id text not null, name text not null, base text not null, trait text, primary key(id));
CREATE INDEX color_aliases_color on color_aliases(color_id);
CREATE INDEX colors_filament on colors(filament_id);
CREATE INDEX filaments_brand on filaments(brand_id);
CREATE INDEX filaments_material on filaments(material);
