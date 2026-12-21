import { type ReactNode, type RefObject, useState } from "react";
import { useAccess } from "../../access";
import { Banner } from "../../ui";
import { useSuggestion } from "../data/linking";
import { FROM_PRINTERS, useArrivalFocus } from "../data/location";
import { mySpoolsAddress } from "../data/remembered-search";
import type { Spool as SpoolType } from "../data/spools";
import { useNarrow } from "../data/use-narrow";
import { useSpool } from "../data/use-spools";
import { StockChange } from "../frame";
import { useFilamentCapabilities } from "../host";
import { LabelCard } from "../label-card";
import { Link } from "../link";
import { Swatch } from "../swatch";
import { ToChoose } from "./choose-filament";
import { Details, WhereItIs } from "./details";
import { DryingCard, useDryingReread } from "./drying-card";
import { useMoves } from "./move";
import { OnOrderBanner } from "./on-order-banner";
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

/** The way back: Printers is the workshop's page, outside the filament app, so the browser opens it. */
function BackLink({ printers }: { printers: boolean }) {
  if (useFilamentCapabilities().printers && printers) {
    return (
      <a className="back" href="/">
        ← Printers
      </a>
    );
  }
  return (
    <Link className="back" href={mySpoolsAddress()}>
      ← My spools
    </Link>
  );
}

/** What the page shows before it has the spool: why not, or that it is loading. */
function NotLoaded({
  back,
  heading,
  code,
  missing,
  error,
}: {
  back: ReactNode;
  heading: RefObject<HTMLHeadingElement | null>;
  code: string;
  missing: boolean;
  error: string | null;
}) {
  return (
    <>
      {back}
      {error ? <Banner>{error}</Banner> : null}
      {missing ? (
        <div className="empty">
          <h1 ref={heading} tabIndex={-1}>
            Spool not found
          </h1>
          <p>No spool has the code {code}.</p>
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

/** The spool's swatch, code, color, details and the actions on it. */
function SpoolTitle({
  spool,
  heading,
  narrow,
  returning,
  setOpen,
  setLinking,
}: {
  spool: SpoolType;
  heading: RefObject<HTMLHeadingElement | null>;
  narrow: boolean;
  returning: boolean;
  setOpen: (open: Open) => void;
  setLinking: (linking: boolean) => void;
}) {
  return (
    <header className="spool-title">
      <Swatch hex={spool.color?.hex ?? null} hexes={spool.color?.hexes} size={narrow ? 52 : 64} />
      <div>
        <p className="spool-code">
          Spool {spool.code}
          <Status spool={spool} />
        </p>
        <h1 ref={heading} tabIndex={-1}>
          {spool.color?.name ?? spool.to_choose ?? "Unknown color"}
        </h1>
        <p className="spool-meta">
          <Meta spool={spool} narrow={narrow} />
        </p>
        <StockChange>
          <CustomLinks spool={spool} onDetails={() => setOpen("details")} onLink={() => setLinking(true)} />
        </StockChange>
      </div>
      <StockChange>
        <HeaderAction
          spool={spool}
          moving={returning}
          onPutOn={() => setOpen("holder")}
          onMove={() => setOpen("move")}
          onOpen={setOpen}
          onLink={spool.custom ? () => setLinking(true) : undefined}
        />
      </StockChange>
    </header>
  );
}

/** What is left on a spool in hand; a spool on order has nothing to weigh until it is received. */
function InHandWeight(props: Parameters<typeof Weight>[0]) {
  return props.spool.on_order ? null : <Weight {...props} />;
}

/**
 * The side cards of a spool in hand: where it is, its details, tags and drying. A spool on order
 * has only its details until it is received.
 */
function InHand({
  spool,
  narrow,
  moves,
  drying,
  setOpen,
  replace,
}: {
  spool: SpoolType;
  narrow: boolean;
  moves: ReturnType<typeof useMoves>;
  drying: ReturnType<typeof useDryingReread>;
  setOpen: (open: Open) => void;
  replace: (spool: SpoolType) => void;
}) {
  const details = <Details spool={spool} onEdit={() => setOpen("edit")} />;
  if (spool.on_order) return details;
  return (
    <>
      <WhereItIs
        spool={spool}
        returning={moves.returning}
        error={moves.error}
        onMove={() => setOpen("move")}
        onReturn={moves.goHome}
      />
      {details}
      <StockChange>
        <Tags
          spool={spool}
          narrow={narrow}
          onAdd={() => setOpen("tag")}
          onLink={() => setOpen("rfid")}
          onChanged={replace}
        />
      </StockChange>
      <DryingCard
        spool={spool}
        narrow={narrow}
        unread={drying.unread}
        onRecord={() => setOpen("drying")}
        onEdit={setOpen}
      />
    </>
  );
}

/** One spool, opened by the code on its label (#123 steps 5.2 and 5.3). */
export function SpoolPage({ code, search = "" }: { code: string; search?: string }) {
  const { spool, missing, error, replace } = useSpool(code);
  const [open, setOpen] = useState<Open>(null);
  const [linking, setLinking] = useState(false);
  const guest = useAccess().role === "guest";
  const suggestion = useSuggestion(guest ? null : spool);
  const moves = useMoves(code, replace);
  const drying = useDryingReread(code, replace);
  const heading = useArrivalFocus<HTMLHeadingElement>(spool !== null || missing);
  const narrow = useNarrow();
  const printers = search.replace(/^\?/, "").split("&").includes(FROM_PRINTERS);
  const back = <BackLink printers={printers} />;
  if (!spool) return <NotLoaded back={back} heading={heading} code={code} missing={missing} error={error} />;
  return (
    <>
      {back}
      <SpoolTitle
        spool={spool}
        heading={heading}
        narrow={narrow}
        returning={moves.returning}
        setOpen={setOpen}
        setLinking={setLinking}
      />
      <StockChange>
        <SpoolLink
          spool={spool}
          suggestion={suggestion}
          linking={linking}
          onReview={() => setLinking(true)}
          onLinked={replace}
          onClose={() => setLinking(false)}
        />
        <ToChoose spool={spool} search={search} onChosen={replace} />
        <UsedUpBanner spool={spool} onChanged={replace} />
        <OnOrderBanner spool={spool} />
      </StockChange>
      <div className="spool-columns">
        <div className="spool-main">
          <InHandWeight spool={spool} narrow={narrow} onChanged={replace} onMove={() => setOpen("holder")} />
          <RecentPrints spool={spool} narrow={narrow} />
          <SpoolDatasheet spool={spool} />
        </div>
        <div className="spool-side">
          <InHand spool={spool} narrow={narrow} moves={moves} drying={drying} setOpen={setOpen} replace={replace} />
          {/* The service records every change to the spool, though the page does not list them, so the preview follows their count. */}
          <LabelCard of={{ spool: spool.code }} revision={spool.history.length} />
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
