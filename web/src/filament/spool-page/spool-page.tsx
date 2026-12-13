import { useState } from "react";
import { Banner } from "../../ui";
import { useSuggestion } from "../data/linking";
import { FROM_PRINTERS, useArrivalFocus } from "../data/location";
import { useNarrow } from "../data/use-narrow";
import { useSpool } from "../data/use-spools";
import { LabelCard } from "../label-card";
import { Link } from "../link";
import { MY_SPOOLS } from "../my-spools/my-spools";
import { Swatch } from "../swatch";
import { Details, WhereItIs } from "./details";
import { DryingCard, useDryingReread } from "./drying-card";
import { useMoves } from "./move";
import { type Open, OpenDialog } from "./open-dialog";
import { RecentPrints } from "./recent-prints";
import { SpoolDatasheet } from "./spool-datasheet";
import { HeaderAction, Meta, meta, Status } from "./spool-header";
import { CustomLinks, SpoolLink } from "./spool-link";
import { Tags } from "./tags";
import { UsedUpBanner } from "./used-up-banner";
import { Weight } from "./weight";
import "./spool-page.css";
import "./spool-changes.css";
import "./weigh.css";
import "../places/one-place.css";
import "../places/places.css";

/** One spool, opened by the number on its label (#123 steps 5.2 and 5.3). */
export function SpoolPage({ number, search = "" }: { number: number; search?: string }) {
  const { spool, missing, error, replace } = useSpool(number);
  const [open, setOpen] = useState<Open>(null);
  const [linking, setLinking] = useState(false);
  const suggestion = useSuggestion(spool);
  const moves = useMoves(number, replace);
  const drying = useDryingReread(number, replace);
  const heading = useArrivalFocus<HTMLHeadingElement>(spool !== null || missing);
  const narrow = useNarrow();
  const printers = search.replace(/^\?/, "").split("&").includes(FROM_PRINTERS);
  // Printers is the workshop's page, outside the filament app, so the browser opens it.
  const back = printers ? (
    <a className="back" href="/">
      ← Printers
    </a>
  ) : (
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
          <p className="spool-meta">
            <Meta spool={spool} narrow={narrow} />
          </p>
          <CustomLinks
            spool={spool}
            suggestion={suggestion}
            onDetails={() => setOpen("details")}
            onLink={() => setLinking(true)}
          />
        </div>
        <HeaderAction
          spool={spool}
          moving={moves.returning}
          onPutOn={() => setOpen("holder")}
          onMove={() => setOpen("move")}
          onOpen={setOpen}
          onLink={suggestion ? () => setLinking(true) : undefined}
        />
      </header>
      <SpoolLink
        suggestion={suggestion}
        linking={linking}
        onReview={() => setLinking(true)}
        onLinked={replace}
        onClose={() => setLinking(false)}
      />
      <UsedUpBanner spool={spool} onChanged={replace} />
      <div className="spool-columns">
        <div className="spool-main">
          <Weight spool={spool} narrow={narrow} onChanged={replace} onMove={() => setOpen("holder")} />
          <RecentPrints spool={spool} narrow={narrow} />
          <SpoolDatasheet spool={spool} />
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
          <Tags
            spool={spool}
            narrow={narrow}
            onAdd={() => setOpen("tag")}
            onLink={() => setOpen("rfid")}
            onChanged={replace}
          />
          <DryingCard
            spool={spool}
            narrow={narrow}
            unread={drying.unread}
            onRecord={() => setOpen("drying")}
            onEdit={setOpen}
          />
          {/* The service records every change to the spool, though the page does not list them, so the preview follows their count. */}
          <LabelCard of={{ spool: spool.number }} revision={spool.history.length} />
        </div>
      </div>
      <OpenDialog
        open={open}
        spool={spool}
        subtitle={meta(spool, false)}
        onChanged={replace}
        onMoved={moves.moved}
        onDried={drying.reread}
        onClose={() => setOpen(null)}
      />
    </>
  );
}
