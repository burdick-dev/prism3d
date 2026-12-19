import type { ReactNode } from "react";
import { DropZone } from "../../drop-zone";
import type { FileKind, InvoiceProblem } from "../data/invoice";
import { catalogAddress, mySpoolsAddress } from "../data/remembered-search";
import { useNarrow } from "../data/use-narrow";
import { Link } from "../link";

/** A step's main card and its context card, side by side on a desk and stacked on a phone. */
export function Columns({ main, context }: { main: ReactNode; context: ReactNode }) {
  return (
    <div className="invoice-columns">
      <div className="invoice-main">{main}</div>
      <aside className="invoice-context">{context}</aside>
    </div>
  );
}

/** Back to My spools, with the filters last used there. */
function Cancel() {
  return (
    <Link className="pill secondary" href={mySpoolsAddress()}>
      Cancel
    </Link>
  );
}

const ACCEPTED = ".pdf,.eml,application/pdf,message/rfc822,image/*";

/** What was dropped or chosen, when it is not one file. Size and kind are the service's to judge. */
function notOneFile(files: ArrayLike<File>, hasFolder: boolean): string | null {
  if (hasFolder || files.length !== 1) return "Choose one invoice PDF, image or saved .eml.";
  return files[0].size ? null : "This file is empty.";
}

/** 01 Document (Figma 729:202, 729:203): one purchase document. */
export function Choose({ onFile }: { onFile: (file: File) => void }) {
  const narrow = useNarrow();
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-choose">
          <p className="invoice-eyebrow">01 / Document</p>
          <h2 id="invoice-choose">Choose one purchase document</h2>
          <DropZone
            label="Invoice file"
            accept={ACCEPTED}
            prompt={narrow ? "Choose a file or take a photo" : "Drop your invoice here"}
            detail="One PDF, image or .eml file"
            release={["Release to read", "One PDF, image or .eml file"]}
            check={notOneFile}
            onSelect={onFile}
          />
          <p className="invoice-note">
            Prism3D reads the file for review. The invoice itself is never saved or logged.
          </p>
          <div className="invoice-actions">
            <Cancel />
          </div>
        </section>
      }
      context={<HowItsRead />}
    />
  );
}

function HowItsRead() {
  return (
    <section className="invoice-card" aria-labelledby="invoice-how">
      <h2 id="invoice-how">How it’s read</h2>
      <p>Bambu Lab invoices and order emails, and Prusa receipts, are read by Prism3D itself, without AI.</p>
      <p className="invoice-note">A photo, or another vendor’s document, needs an AI provider.</p>
    </section>
  );
}

/** 01 Reading (Figma 729:217, 729:218): the file is with the service until it answers. */
export function Reading({ name, onCancel }: { name: string; onCancel: () => void }) {
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-reading" aria-busy="true">
          <p className="invoice-eyebrow">01 / Reading</p>
          <h2 id="invoice-reading">Reading {name}</h2>
          <p role="status">Reading purchase lines, pack sizes and discounts.</p>
          <div className="invoice-actions">
            <button type="button" className="pill secondary" onClick={onCancel}>
              Cancel
            </button>
          </div>
        </section>
      }
      context={
        <section className="invoice-card" aria-labelledby="invoice-before">
          <h2 id="invoice-before">Before import</h2>
          <p>No spools are saved while the file is read.</p>
        </section>
      }
    />
  );
}

const problems: Record<Exclude<InvoiceProblem["code"], "no_parser">, [string, string]> = {
  unreadable: ["We couldn’t read this file", "Choose an unlocked PDF, a readable image or a complete .eml export."],
  too_large: [
    "File exceeds the upload limit",
    "Use a smaller image or the original invoice PDF. No spools were added.",
  ],
  not_supported: [
    "Choose one supported file",
    "Use one invoice PDF, image or saved .eml. Outlook .msg, links and multiple files aren’t supported.",
  ],
  failed: ["The file wasn’t read", "Prism3D couldn’t reach the filament service. Try again."],
};

/** Try another document (Figma 729:208–729:215): why, and how to recover. */
export function Problem({ problem, onAgain }: { problem: InvoiceProblem; onAgain: () => void }) {
  const [title, recovery] = problem.code === "no_parser" ? ["", ""] : problems[problem.code];
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-problem">
          <p className="invoice-eyebrow">Try another document</p>
          <h2 id="invoice-problem">{title}</h2>
          <p role="alert">{recovery}</p>
          <div className="invoice-actions">
            <button type="button" className="pill primary" onClick={onAgain}>
              Choose another file
            </button>
            <Cancel />
          </div>
        </section>
      }
      context={<NothingSaved />}
    />
  );
}

function NothingSaved() {
  return (
    <section className="invoice-card" aria-labelledby="invoice-nothing">
      <h2 id="invoice-nothing">Nothing saved</h2>
      <p>Prism3D does not keep or log the invoice.</p>
    </section>
  );
}

const kinds: Record<FileKind, string> = { pdf: "PDF", email: "email", image: "photo" };

/** A provider is needed (Figma 729:221, 729:222): no parser reads it, and no file went to AI. */
export function NoParser({ kind, onAgain }: { kind: FileKind; onAgain: () => void }) {
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-provider">
          <p className="invoice-eyebrow">No file sent to AI</p>
          <h2 id="invoice-provider">A provider is needed</h2>
          <p role="alert">
            Prism3D reads Bambu Lab invoices and order emails, and Prusa receipts, by itself. This {kinds[kind]} needs
            an AI provider{kind === "image" ? " whose model reads images" : ""}.
          </p>
          <div className="invoice-actions">
            <button type="button" className="pill primary" onClick={onAgain}>
              Choose another file
            </button>
            <Cancel />
          </div>
        </section>
      }
      context={
        <section className="invoice-card" aria-labelledby="invoice-optional">
          <h2 id="invoice-optional">Optional</h2>
          <p>You can always add the spools by hand.</p>
          <Link className="pill secondary" href={catalogAddress()}>
            Add a spool
          </Link>
        </section>
      }
    />
  );
}
