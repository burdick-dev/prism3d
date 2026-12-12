import { useState } from "react";
import { Banner } from "../../ui";
import type { DryingRun } from "../data/drying";
import { navigate, useArrivalFocus } from "../data/location";
import { getSpool, type Spool } from "../data/spools";
import { useNarrow } from "../data/use-narrow";
import { useSpool } from "../data/use-spools";
import { EditDrying } from "../drying/edit-drying";
import { RecordDrying } from "../drying/record-drying";
import { LabelCard, toLabel } from "../label-card";
import { Link } from "../link";
import { MY_SPOOLS } from "../my-spools/my-spools";
import { Swatch } from "../swatch";
import { Details, WhereItIs } from "./details";
import { DryingCard } from "./drying-card";
import { EditSpool } from "./edit-spool";
import { Move, useMoves } from "./move";
import { PutOn } from "./put-on";
import { AddTag, Tags } from "./tags";
import { UsedUpBanner } from "./used-up-banner";
import { SCALE_FIELD } from "./weigh";
import { Weight } from "./weight";
import "./spool-page.css";
import "./spool-changes.css";
import "./weigh.css";
import "../places/one-place.css";
import "../places/places.css";

/** A dialog by name, or the drying run Edit drying is open on. */
type Open = "edit" | "holder" | "move" | "tag" | "drying" | DryingRun | null;

/** One spool, opened by the number on its label (#123 steps 5.2 and 5.3). */
export function SpoolPage({ number }: { number: number }) {
  const { spool, missing, error, replace } = useSpool(number);
  const [open, setOpen] = useState<Open>(null);
  const moves = useMoves(number, replace);
  const heading = useArrivalFocus<HTMLHeadingElement>(spool !== null || missing);
  const narrow = useNarrow();
  const back = (
    <Link className="back" href={MY_SPOOLS}>
      ← My spools
    </Link>
  );
  if (!spool) {
    return (
      <>
        {back}
        {error ? <Banner>{error}</Banner> : null}
        {missing ? (
          <div className="empty">
            <h1 ref={heading} tabIndex={-1}>
              Spool not found
            </h1>
            <p>No spool has the number {number}.</p>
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
  return (
    <>
      {back}
      <header className="spool-title">
        <Swatch hex={spool.color?.hex ?? null} hexes={spool.color?.hexes} size={narrow ? 52 : 64} />
        <div>
          <p className="spool-number">
            Spool #{spool.number}
            <Status spool={spool} />
          </p>
          <h1 ref={heading} tabIndex={-1}>
            {spool.color?.name ?? "Unknown color"}
          </h1>
          <p className="spool-meta">{meta(spool, narrow)}</p>
        </div>
        <HeaderAction
          spool={spool}
          moving={moves.returning}
          onPutOn={() => setOpen("holder")}
          onMove={() => setOpen("move")}
        />
      </header>
      <UsedUpBanner spool={spool} onChanged={replace} />
      <div className="spool-columns">
        <div className="spool-main">
          <Weight spool={spool} narrow={narrow} onChanged={replace} onMove={() => setOpen("holder")} />
        </div>
        <div className="spool-side">
          <WhereItIs
            spool={spool}
            returning={moves.returning}
            error={moves.error}
            onMove={() => setOpen("move")}
            onReturn={moves.goHome}
          />
          <Details spool={spool} onEdit={() => setOpen("edit")} />
          <Tags spool={spool} narrow={narrow} onAdd={() => setOpen("tag")} onChanged={replace} />
          <DryingCard spool={spool} narrow={narrow} onRecord={() => setOpen("drying")} onEdit={setOpen} />
          {/* The service records every change to the spool, though the page does not list them, so the preview follows their count. */}
          <LabelCard of={{ spool: spool.number }} revision={spool.history.length} />
        </div>
      </div>
      <OpenDialog open={open} spool={spool} onChanged={replace} onMoved={moves.moved} onClose={() => setOpen(null)} />
    </>
  );
}

/** The dialog the page has open, if any. */
function OpenDialog({
  open,
  spool,
  onChanged,
  onMoved,
  onClose,
}: {
  open: Open;
  spool: Spool;
  onChanged: (spool: Spool) => void;
  onMoved: ReturnType<typeof useMoves>["moved"];
  onClose: () => void;
}) {
  // A drying run spans several spools, so its dialogs answer with no spool: read this one again.
  const reread = async () => {
    const again = await getSpool(spool.number);
    if (again) onChanged(again);
  };
  if (open !== null && typeof open === "object") return <EditDrying run={open} onSaved={reread} onClose={onClose} />;
  switch (open) {
    case "edit":
      return (
        <EditSpool
          spool={spool}
          subtitle={meta(spool, false)}
          onChanged={onChanged}
          onDeleted={() => navigate(MY_SPOOLS)}
          onClose={onClose}
        />
      );
    case "holder":
      return <PutOn spool={spool} onChanged={onChanged} onClose={onClose} />;
    case "move":
      return <Move spool={spool} onMoved={onMoved} onClose={onClose} />;
    case "tag":
      return <AddTag spool={spool} onChanged={onChanged} onClose={onClose} />;
    case "drying":
      return (
        <RecordDrying
          placeId={spool.place?.kind === "dryer" ? spool.place.id : null}
          spools={[spool]}
          onSaved={reread}
          onClose={onClose}
        />
      );
    default:
      return null;
  }
}

/**
 * Update weight brings the scale field into view; a refill with no holder is put on a reusable
 * spool first. A used up spool has neither.
 */
function HeaderAction({
  spool,
  moving,
  onPutOn,
  onMove,
}: {
  spool: Spool;
  moving: boolean;
  onPutOn: () => void;
  onMove: () => void;
}) {
  if (spool.archived_at) return null;
  const weigh = () => {
    const field = document.getElementById(SCALE_FIELD);
    field?.scrollIntoView?.({ block: "center" });
    field?.focus();
  };
  return (
    <div className="spool-head-actions">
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
function Status({ spool }: { spool: Spool }) {
  const status = spool.archived_at
    ? { tone: "used", text: spool.archive_reason ? "Archived" : "Used up" }
    : spool.place?.kind === "printer"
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

/** "Panchroma Basic PLA · PLA · 1.75 mm · #5EBDDB · TD 1.5"; shorter on a phone. */
function meta(spool: Spool, narrow: boolean): string {
  const filament = spool.filament;
  if (!filament) return "Its color has left the Open Filament Database.";
  const parts = [`${filament.brand} ${filament.name}`];
  if (!narrow) {
    parts.push(filament.material);
    if (filament.diameters.length) parts.push(`${filament.diameters.join(" / ")} mm`);
  }
  const hex = spool.color?.hex;
  if (hex) parts.push(`#${hex.replace(/^#/, "").toUpperCase()}`);
  const td = spool.color?.transmission_distance;
  if (td != null) parts.push(`TD ${td}`);
  return parts.join(" · ");
}
