import { materialName } from "../../material";
import { colorHref } from "../data/catalog";
import type { Spool } from "../data/spools";
import { toLabel } from "../label-card";
import { Link } from "../link";
import { MoreMenu } from "./more-menu";
import type { Open } from "./open-dialog";
import { SCALE_FIELD } from "./weigh";
import "./spool-header.css";

/**
 * Update weight brings the scale field into view; a refill with no holder is put on a reusable
 * spool first. A used up spool has neither.
 */
export function HeaderAction({
  spool,
  moving,
  onPutOn,
  onMove,
  onOpen,
  onLink,
}: {
  spool: Spool;
  moving: boolean;
  onPutOn: () => void;
  onMove: () => void;
  onOpen: (open: Open) => void;
  /** Opens Link to the catalog, for a custom spool the catalog now has. */
  onLink?: () => void;
}) {
  const more = (
    <MoreMenu code={spool.code} onEdit={() => onOpen("edit")} onDetails={() => onOpen("details")} onLink={onLink} />
  );
  if (spool.archived_at) return <div className="spool-head-actions">{more}</div>;
  const weigh = () => {
    const field = document.getElementById(SCALE_FIELD);
    field?.scrollIntoView?.({ block: "center" });
    field?.focus();
  };
  return (
    <div className="spool-head-actions">
      {more}
      <button type="button" className="pill secondary" onClick={toLabel}>
        Print label
      </button>
      <button type="button" className="pill secondary" disabled={moving} onClick={onMove}>
        Move
      </button>
      {spool.holder || spool.bought_as !== "refill" ? (
        <button type="button" className="pill primary" onClick={weigh}>
          Update weight
        </button>
      ) : (
        <button type="button" className="pill primary" onClick={onPutOn}>
          Put on a reusable spool
        </button>
      )}
    </div>
  );
}

/** Where the spool is, when that is worth a badge. */
export function Status({ spool }: { spool: Spool }) {
  const status = spool.archived_at
    ? { tone: "used", text: spool.archive_reason ? "Archived" : "Used up" }
    : spool.place?.kind === "ams" || spool.place?.kind === "external"
      ? { tone: "printing", text: "In a printer" }
      : spool.place?.kind === "dryer"
        ? { tone: "drying", text: "Drying" }
        : spool.place
          ? null
          : { tone: "none", text: "Not placed" };
  if (!status) return null;
  return (
    <span className="status-pill">
      <span className={`status-dot ${status.tone}`} aria-hidden="true" />
      {status.text}
    </span>
  );
}

/**
 * The header's filament and color line, "Panchroma Basic PLA · PLA · 1.75 mm · #5EBDDB · TD 1.5",
 * shorter on a phone. A linked spool's filament opens its color in the catalog; a custom spool's
 * line starts "Custom spool" and links nowhere.
 */
export function Meta({ spool, narrow }: { spool: Spool; narrow: boolean }) {
  const [name, ...rest] = metaParts(spool, narrow);
  if (spool.custom || !spool.filament || !spool.color?.id || name === undefined) return <>{meta(spool, narrow)}</>;
  return (
    <>
      <Link href={colorHref(spool.color.id)}>{name}</Link>
      {rest.map((part) => ` · ${part}`).join("")}
    </>
  );
}

export function meta(spool: Spool, narrow: boolean): string {
  return metaParts(spool, narrow).join(" · ");
}

function metaParts(spool: Spool, narrow: boolean): string[] {
  const filament = spool.filament;
  if (!filament) return ["Its color has left the Open Filament Database."];
  const parts = [...(spool.custom ? ["Custom spool"] : []), `${filament.brand} ${filament.name}`];
  if (!narrow) {
    parts.push(materialName(filament.material));
    if (filament.diameters.length) parts.push(`${filament.diameters.join(" / ")} mm`);
  }
  const hex = spool.color?.hex;
  if (hex) parts.push(`#${hex.replace(/^#/, "").toUpperCase()}`);
  const td = spool.color?.transmission_distance;
  if (td != null) parts.push(`TD ${td}`);
  return parts;
}
