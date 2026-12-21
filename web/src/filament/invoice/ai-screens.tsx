import type { ReactNode } from "react";
import { settingsPath } from "../../settings/paths";
import type { AiFailure } from "../data/ai-reading";
import type { FileKind } from "../data/invoice";
import { Columns } from "./intake";
import { ReadingMark } from "./reading-mark";

/** What the card calls each kind of file. */
export const fileLabels: Record<FileKind, string> = {
  image: "Receipt photo",
  pdf: "Invoice PDF",
  email: "Order email",
};

/** Where the person's invoice models are chosen. Following it leaves the import; the file goes with it. */
export const INVOICE_READING = settingsPath("filament");

/** How the reading notice says why the preferred model gave way to the backup. */
const gaveWay: Record<string, string> = {
  timeout: "did not answer in time",
  unreachable: "could not be reached",
  file_refused: "could not read the file",
  key_refused: "was refused by its provider",
  usage_limit: "reached its plan’s usage limit",
};

export function ContextCard({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section className="invoice-card" aria-labelledby={id}>
      <h2 id={id}>{title}</h2>
      <p>{children}</p>
    </section>
  );
}

export type Card = { title: string; sub?: string; notice: ReactNode; actions: ReactNode; busy?: boolean };

/** A step's card: what was sent, which models, what happened, and what to do. */
export function AiCard({ title, sub, notice, actions, busy }: Card) {
  // Not aria-busy: the status inside must be announced when the backup starts reading.
  return (
    <section className="invoice-card" aria-labelledby="invoice-ai">
      {busy ? (
        <div className="reading-head">
          <ReadingMark labelledBy="invoice-ai" />
          <div>
            <h2 id="invoice-ai">{title}</h2>
            <p>{sub}</p>
          </div>
        </div>
      ) : (
        <>
          <h2 id="invoice-ai">{title}</h2>
          {sub && <p>{sub}</p>}
        </>
      )}
      <p className="invoice-warning" role={busy ? "status" : "alert"}>
        {notice}
      </p>
      <div className="invoice-actions">{actions}</div>
    </section>
  );
}

type ReadingProps = { name: string; file: FileKind; backup: AiFailure | null; onStop: () => void };

/**
 * Reading with AI (Figma 1034:36823, 1034:36851): the preferred model, or the backup after it failed.
 * The printing mark runs on, unbroken, when the backup takes over.
 */
export function AiReading({ name, file, backup, onStop }: ReadingProps) {
  const notice = backup
    ? `Your preferred model ${gaveWay[backup.code] ?? "failed"}, so your backup model is reading this file. This can take a minute or two. No spools are saved while it reads.`
    : "Reading your invoice with AI. This can take a minute or two. No spools are saved while it reads.";
  const stop = (
    <button type="button" className="pill secondary" onClick={onStop}>
      Stop reading
    </button>
  );
  return (
    <Columns
      main={
        <AiCard title="Reading with AI" sub={`${fileLabels[file]} · ${name}`} notice={notice} actions={stop} busy />
      }
      context={
        <ContextCard id="invoice-before" title="Before import">
          You review every line before anything is added. Stopping discards the file here; what was already sent to the
          provider can’t be recalled.
        </ContextCard>
      }
    />
  );
}
