import { materialName } from "../../material";
import { colorHref } from "../data/catalog";
import { weight } from "../data/format";
import { receiveHref } from "../data/on-order";
import { HOLDING, type Spool } from "../data/spools";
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
  onLink?: (() => void) | undefined;
}) {
  // A spool whose filament is to be chosen has no values to edit or copy until it is.
  const chosen = !spool.to_choose;
  const more = (
    <MoreMenu
      code={spool.code}
      copyable={chosen}
      onEdit={() => onOpen("edit")}
      onDetails={chosen ? () => onOpen("details") : undefined}
      onLink={onLink}
    />
  );
  // A removed spool offers only Restore, in its banner.
  if (spool.removed_at) return null;
  return (
    <div className="spool-head-actions">
      {more}
      <Actions spool={spool} moving={moving} onPutOn={onPutOn} onMove={onMove} />
    </div>
  );
}

type ActionsProps = { spool: Spool; moving: boolean; onPutOn: () => void; onMove: () => void };

/** Receive for a spool on order; what a spool in stock offers; nothing for a used-up one. */
function Actions({ spool, ...props }: ActionsProps) {
  if (spool.on_order) return <ReceiveLink code={spool.code} />;
  return spool.archived_at ? null : <InStock spool={spool} {...props} />;
}

/** Receive for a spool on order, which has no place, weight or label to print until it arrives. */
export function ReceiveLink({ code }: { code: string }) {
  return (
    <Link className="pill primary" href={receiveHref([code])}>
      Receive
    </Link>
  );
}

/** Brings the scale field into view and puts the cursor in it. */
function weigh() {
  const field = document.getElementById(SCALE_FIELD);
  field?.scrollIntoView?.({ block: "center" });
  field?.focus();
}

/** What a spool in stock offers beside More. */
function InStock({ spool, moving, onPutOn, onMove }: ActionsProps) {
  const weighable = spool.holder || spool.bought_as !== "refill";
  return (
    <>
      <button type="button" className="pill secondary" onClick={toLabel}>
        Print label
      </button>
      <button type="button" className="pill secondary" disabled={moving} onClick={onMove}>
        Move
      </button>
      <button type="button" className="pill primary" onClick={weighable ? weigh : onPutOn}>
        {weighable ? "Update weight" : "Put on a reusable spool"}
      </button>
    </>
  );
}

type Badge = { tone: string; text: string } | null;

/** A spool out of the library: removed, archived or used up. */
function finished(spool: Spool): Badge {
  if (spool.removed_at) return { tone: "removed", text: "Removed" };
  if (spool.archived_at) return { tone: "used", text: spool.archive_reason ? "Archived" : "Used up" };
  return null;
}

/** Where a spool in use is, when that is worth a badge. */
function placed(spool: Spool): Badge {
  const kind = spool.place?.kind;
  if (kind === "ams" || kind === "external") return { tone: "printing", text: "In a printer" };
  if (kind === "dryer") return { tone: "drying", text: "Drying" };
  return spool.place ? null : { tone: "none", text: HOLDING };
}

/** A spool bought but not yet received. */
const ordered = (spool: Spool): Badge => (spool.on_order ? { tone: "none", text: "On order" } : null);

/** Where the spool is, when that is worth a badge. */
export function Status({ spool }: { spool: Spool }) {
  const status = ordered(spool) ?? finished(spool) ?? placed(spool);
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
  if (spool.to_choose) return ["Filament to be chosen", weight(spool.starting_grams)];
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
