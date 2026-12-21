import { Banner } from "../../ui";
import { useArrivalFocus } from "../data/location";
import { useFilament } from "../data/use-catalog";
import { useFilamentCapabilities } from "../host";
import { Link } from "../link";
import { Adding } from "./adding";
import { ChooseStart } from "./choose-start";
import { CustomSpool } from "./custom-spool";
import { AddFromSlot } from "./from-slot";
import { AddLike } from "./like";
import { NotInCatalog } from "./not-in-catalog";
import "./add-spool.css";
import { catalogAddress } from "../data/remembered-search";

export const ADD_SPOOL = "/filament/spools/new";

/**
 * Where Add a spool opens for a color of a filament; with `from`, for a printer's slot whose
 * color was chosen in the catalog.
 */
export function addSpoolHref(filament: string, color: string, from = ""): string {
  if (!from) return `${ADD_SPOOL}?${new URLSearchParams({ filament, color })}`;
  const slot = new URLSearchParams(from);
  slot.set("chosen_filament", filament);
  slot.set("chosen_color", color);
  return `${ADD_SPOOL}?${slot}`;
}

/**
 * Adds spools of one catalog color (#10, #123 step 5.2), or the spool in a printer's slot when
 * the printer card's Add this spool opened it (#12). With nothing chosen yet, it asks how to start.
 */
export function AddSpool({ search }: { search: string }) {
  const params = new URLSearchParams(search);
  const { printers } = useFilamentCapabilities();
  if (params.size === 0) return <ChooseStart />;
  if (printers && params.has("printer")) return <AddFromSlot params={params} />;
  if (params.has("custom")) return <CustomSpool params={params} />;
  if (params.has("like")) return <AddLike params={params} />;
  if (!printers && !params.has("filament")) return <ChooseStart />;
  return <AddFromCatalog params={params} />;
}

function AddFromCatalog({ params }: { params: URLSearchParams }) {
  const { page, missing, error } = useFilament(params.get("filament") ?? "");
  const color = page?.filament.colors.find((each) => each.id === params.get("color")) ?? null;
  const heading = useArrivalFocus<HTMLHeadingElement>(page !== null || missing || error !== null);
  const back = (
    <Link className="back" href={catalogAddress()}>
      ← Catalog
    </Link>
  );
  if (page && color) return <Adding key={color.id} filament={page.filament} color={color} back={back} />;
  const lost = missing || (page !== null && !color);
  return (
    <>
      {back}
      {error ? <Banner>{error}</Banner> : null}
      {lost ? (
        <div className="empty">
          <h1 ref={heading} tabIndex={-1}>
            Color not found
          </h1>
          <p>The catalog has no such color. Choose one from a filament's page.</p>
          <NotInCatalog />
        </div>
      ) : null}
      {!page && !lost && !error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
    </>
  );
}
