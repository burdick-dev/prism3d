import { Banner } from "../../ui";
import { addSpoolHref } from "../add-spool/add-spool";
import { heldBack, notesByTile } from "../data/errata";
import { summary } from "../data/format";
import { useArrivalFocus } from "../data/location";
import { fromOf } from "../data/printer-slot";
import { useFilament } from "../data/use-catalog";
import { Attribution, StockChange } from "../frame";
import { Link } from "../link";
import { Colors } from "./colors";
import { Datasheet } from "./datasheet";
import { materialTiles, printTiles, Sizes, Tiles } from "./settings";
import { typeNote } from "./typed";
import { YourSpools } from "./your-spools";
import "./filament-page.css";
import { catalogAddress } from "../data/remembered-search";

/**
 * One filament (Figma 175:3273): its colors, how to print it, its material, the sizes it is sold
 * in, its data sheet, and your spools of it.
 */
export function FilamentPage({ id, search = "" }: { id: string; search?: string }) {
  const from = fromOf(search);
  const { page, missing, error } = useFilament(id);
  const heading = useArrivalFocus<HTMLHeadingElement>(page !== null || missing);
  const back = (
    <Link className="back" href={catalogAddress()}>
      ← Catalog
    </Link>
  );
  if (error || missing) {
    return (
      <>
        {back}
        {error ? <Banner>{error}</Banner> : null}
        {missing ? (
          <div className="empty">
            <h1 ref={heading} tabIndex={-1}>
              Filament not found
            </h1>
            <p>The catalog has no filament at this address.</p>
          </div>
        ) : null}
      </>
    );
  }
  if (!page) {
    return (
      <>
        {back}
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      </>
    );
  }
  const filament = page.filament;
  const first = filament.colors[0];
  const held = heldBack(filament.errata);
  const notes = notesByTile(held);
  return (
    <>
      {back}
      <header className="filament-header filament-title">
        <div>
          <p className="brand">{filament.brand.name}</p>
          <h1 ref={heading} tabIndex={-1}>
            {filament.name}
          </h1>
          <p>
            {summary(filament.material, filament.diameters, filament.colors.length, filament.diameter_tolerance)}
            {typeNote(filament)}
          </p>
        </div>
        {first ? (
          // The form starts on the first color; its Change link comes back here to pick another.
          <StockChange>
            <Link className="pill primary" href={addSpoolHref(filament.id, first.id, from)}>
              Add a spool
            </Link>
          </StockChange>
        ) : null}
      </header>
      <div className="filament-columns">
        <div className="filament-main">
          <Colors colors={filament.colors} owned={page.owned} from={from} />
          <Datasheet filament={filament} held={held} />
        </div>
        <div className="filament-side">
          <Tiles
            id="settings-title"
            title="Print settings"
            tiles={printTiles(filament)}
            sources={filament.sources}
            notes={notes}
          />
          <Tiles
            id="material-title"
            title="Material"
            tiles={materialTiles(filament)}
            sources={filament.sources}
            notes={notes}
          />
          <Sizes filament={filament} />
        </div>
      </div>
      <YourSpools title="Your spools" filament={filament.id} />
      <Attribution text={page.attribution} />
    </>
  );
}
