import { Banner } from "../../ui";
import { summary } from "../data/format";
import { useArrivalFocus } from "../data/location";
import { useFilament } from "../data/use-catalogue";
import { Attribution } from "../frame";
import { Link } from "../link";
import { Colours } from "./colours";
import { PrintSettings, Sizes } from "./settings";
import "./filament-page.css";

/** One filament: its colours, how to print it, and the sizes it is sold in. */
export function FilamentPage({ id }: { id: string }) {
  const { page, missing, error } = useFilament(id);
  const heading = useArrivalFocus<HTMLHeadingElement>(page !== null || missing);
  const back = (
    <Link className="back" href="/filament/catalogue">
      ← Catalogue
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
            <p>The catalogue has no filament at this address.</p>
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
  return (
    <>
      {back}
      <header className="filament-header filament-title">
        <div>
          <p className="brand">{filament.brand.name}</p>
          <h1 ref={heading} tabIndex={-1}>
            {filament.name}
          </h1>
          <p>{summary(filament.material, filament.diameters, filament.colours.length)}</p>
        </div>
        {filament.data_sheet_url ? (
          <a className="pill secondary" href={filament.data_sheet_url} rel="noreferrer" target="_blank">
            Data sheet
          </a>
        ) : null}
      </header>
      <div className="filament-columns">
        <Colours filament={filament.id} colours={filament.colours} owned={page.owned} />
        <div className="filament-side">
          <PrintSettings filament={filament} />
          <Sizes filament={filament} />
        </div>
      </div>
      <Attribution text={page.attribution} />
    </>
  );
}
