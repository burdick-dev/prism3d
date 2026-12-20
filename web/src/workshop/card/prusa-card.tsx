import { useId, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { type PrusaFleet, type PrusaPrinter, usePrusaAction } from "../data/use-prusa-fleet";
import { Machine } from "./machine";
import "./prusa-card.css";

/** A saved check, not a shared printer session. No live readings or control routes apply. */
export function PrusaCard({ printer, fleet }: { printer: PrusaPrinter; fleet: PrusaFleet }) {
  const title = useId();
  const [removing, setRemoving] = useState(false);
  const { busy, run, reset, notice } = usePrusaAction(printer, fleet);
  function confirm(open: boolean) {
    if (busy) return;
    reset();
    setRemoving(open);
  }
  return (
    <article className="card prusa-card" aria-labelledby={title}>
      <header>
        <span className="well">
          <Machine drawing="single" />
        </span>
        <div>
          <h3 id={title}>{printer.name}</h3>
          <p>
            {printer.model && <span>{printer.model}</span>}
            <span>
              Connection: <span>{printer.connection}</span>
            </span>
            {printer.location && <span>{printer.location}</span>}
          </p>
        </div>
      </header>
      <PrusaCheck printer={printer} />
      <div className="actions">
        <Button type="button" disabled={busy} onClick={() => run("refresh")}>
          {busy && !removing ? "Refreshing…" : "Refresh"}
        </Button>
        <Button type="button" className="link danger" disabled={busy} onClick={() => confirm(true)}>
          Remove
        </Button>
      </div>
      {removing ? (
        <ConfirmDialog
          title={`Remove ${printer.name}?`}
          confirm="Remove printer"
          busyConfirm="Removing…"
          notice={notice}
          busy={busy}
          onCancel={() => confirm(false)}
          onConfirm={() => run("remove")}
        >
          Remove this printer only from your profile. Your Prusa connection ({printer.connection}), shared printers and
          other profiles stay unchanged.
        </ConfirmDialog>
      ) : notice ? (
        <Banner>{notice}</Banner>
      ) : null}
    </article>
  );
}

function PrusaCheck({ printer: { online, state, checked_at } }: { printer: PrusaPrinter }) {
  return (
    <div className="prusa-check" aria-live="polite">
      {online !== null && (
        <span className="state" data-online={online}>
          <i aria-hidden="true" />
          {online ? "Online" : "Offline"}
        </span>
      )}
      {state && <span>{state}</span>}
      <p>
        Last checked <time dateTime={checked_at}>{new Date(checked_at).toLocaleString()}</time>
      </p>
    </div>
  );
}
