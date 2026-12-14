import { Banner } from "../../ui";
import { addSpoolHref } from "../add-spool/add-spool";
import { type Color, type Filament, filamentHref } from "../data/catalog";
import { grams, NONE, sourceName, swatchFill } from "../data/format";
import { useArrivalFocus } from "../data/location";
import { fromOf } from "../data/printer-slot";
import { useColor } from "../data/use-catalog";
import { printTiles, sizeName, Tiles } from "../filament-page/settings";
import { YourSpools } from "../filament-page/your-spools";
import { Attribution } from "../frame";
import { LabelCard, toLabel } from "../label-card";
import { Link } from "../link";
import { Swatch } from "../swatch";
import { colorMeta, colorStores, colorValues, productNote } from "./color-values";
import "../filament-page/filament-page.css";
import "./color-page.css";
import { catalogAddress } from "../data/remembered-search";

/**
 * One color of a filament (Figma 177:3111, phone 178:3273): its swatches and codes, how it is
 * sold, your spools of it, and how to print it.
 */
export function ColorPage({ id, search = "" }: { id: string; search?: string }) {
  const { page, missing, error } = useColor(id);
  const heading = useArrivalFocus<HTMLHeadingElement>(page !== null || missing);
  if (!page) {
    return (
      <>
        <Link className="back" href={catalogAddress()}>
          ← Catalog
        </Link>
        {error ? <Banner>{error}</Banner> : null}
        {missing ? (
          <div className="empty">
            <h1 ref={heading} tabIndex={-1}>
              Color not found
            </h1>
            <p>The catalog has no color at this address.</p>
          </div>
        ) : null}
        {!missing && !error ? (
          <p className="quiet" aria-live="polite">
            Loading…
          </p>
        ) : null}
      </>
    );
  }
  const { filament, color, owned } = page;
  return (
    <>
      <Link className="back" href={filamentHref(filament.id)}>
        ← {filament.name}
      </Link>
      <header className="filament-title color-title">
        <Swatch hex={color.hex} hexes={color.hexes} size={64} />
        <div>
          <p className="brand">
            {filament.brand.name} {filament.name}
          </p>
          <h1 ref={heading} tabIndex={-1}>
            {color.name}
          </h1>
          <p>{colorMeta(filament, color, owned)}</p>
        </div>
        <div className="color-head-actions">
          <button type="button" className="pill secondary" onClick={toLabel}>
            Print label
          </button>
          <Link className="pill primary" href={addSpoolHref(filament.id, color.id, fromOf(search))}>
            Add a spool
          </Link>
        </div>
      </header>
      <div className="color-columns">
        <div className="color-main">
          <ColorCard color={color} />
          <ProductDetails filament={filament} color={color} />
        </div>
        <div className="color-side">
          <YourSpools title="Your spools of this color" filament={filament.id} color={color.id} />
          <Tiles
            id="settings-title"
            title="Print settings"
            note="The same for every color"
            tiles={printTiles(filament).slice(0, 2)}
            sources={filament.sources}
          >
            <Link className="more" href={filamentHref(filament.id)}>
              All settings on {filament.name} →
            </Link>
          </Tiles>
          <LabelCard of={{ color: color.id }} />
        </div>
      </div>
      <Attribution text={page.attribution} />
    </>
  );
}

/** The catalog's color beside the measured swatch and its photos, then the color's codes. */
function ColorCard({ color }: { color: Color }) {
  const measured = color.measured;
  const catalogSource = color.sources.hex;
  return (
    <section className="filament-panel color-card" aria-labelledby="color-title">
      <header className="panel-head">
        <h2 id="color-title">Color</h2>
        <p>TD is transmission distance, for HueForge</p>
      </header>
      <ul className="color-swatches">
        <li>
          <span className="color-block" style={{ background: swatchFill(color.hex, color.hexes) }} />
          <p className="name">Catalog color</p>
          <p className="notes">
            {[color.hex ?? NONE, catalogSource ? sourceName(catalogSource) : null].filter(Boolean).join(" · ")}
          </p>
        </li>
        {measured?.hex ? (
          <li>
            <span className="color-block" style={{ background: swatchFill(measured.hex) }} />
            <p className="name">Measured</p>
            <p className="notes">
              {measured.hex} · <Credit url={measured.url} />
            </p>
          </li>
        ) : null}
        {measured?.front_photo ? (
          <Photo src={measured.front_photo} label="Swatch, front" url={measured.url} name={color.name} />
        ) : null}
        {measured?.back_photo ? (
          <Photo src={measured.back_photo} label="Swatch, back" url={measured.url} name={color.name} />
        ) : null}
      </ul>
      <dl className="color-values">
        {colorValues(color).map((value) => (
          <div key={value.label}>
            <dt>{value.label}</dt>
            <dd>
              <span className="value">{value.value}</span>
              <span className="source">{value.source}</span>
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** A link to the swatch's page at FilamentColors.xyz, which its license asks for. */
function Credit({ url }: { url: string }) {
  return (
    <a href={url} rel="noreferrer" target="_blank">
      {sourceName("filamentcolors")}
    </a>
  );
}

/** A photo of the printed swatch, linked from FilamentColors.xyz, not copied (ADR 0016). */
function Photo({ src, label, url, name }: { src: string; label: string; url: string; name: string }) {
  return (
    <li>
      <img className="color-block" src={src} alt={`${label} of ${name}`} loading="lazy" />
      <p className="name">{label}</p>
      <p className="notes">
        Photo · <Credit url={url} />
      </p>
    </li>
  );
}

/** Each size of the color, its codes and empty spool, and where to buy it. */
function ProductDetails({ filament, color }: { filament: Filament; color: Color }) {
  if (color.sizes.length === 0) return null;
  const several = filament.diameters.length > 1;
  const note = productNote(color);
  return (
    <section className="filament-panel product-details" aria-labelledby="product-title">
      <header className="panel-head">
        <h2 id="product-title">Product details</h2>
        <p>For each size of this color</p>
      </header>
      <table>
        <thead>
          <tr>
            <th scope="col">Size</th>
            <th scope="col">SKU</th>
            <th scope="col">GTIN / EAN</th>
            <th scope="col">Empty spool</th>
          </tr>
        </thead>
        <tbody>
          {color.sizes.map((size) => (
            <tr key={`${size.weight}-${size.diameter}-${size.refill}`}>
              <th scope="row">{sizeName(size, several)}</th>
              <td data-label="SKU" className={size.sku ? undefined : "none"}>
                {size.sku ?? NONE}
              </td>
              <td data-label="GTIN" className={size.barcode ? undefined : "none"}>
                {size.barcode ?? NONE}
              </td>
              <td data-label="empty spool" className={size.empty_spool_weight !== null ? undefined : "none"}>
                {size.empty_spool_weight !== null ? grams(size.empty_spool_weight) : NONE}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {note ? <p className="notes">{note}</p> : null}
      <div className="stores">
        {colorStores(color).map((store) => (
          <a key={store.store} className="buy" href={store.url} rel="noreferrer" target="_blank">
            Buy at {store.store} ↗
          </a>
        ))}
      </div>
    </section>
  );
}
