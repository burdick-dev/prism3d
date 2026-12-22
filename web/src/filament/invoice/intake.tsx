import type { ReactNode } from "react";
import { DropZone } from "../../drop-zone";
import { settingsPath } from "../../settings/paths";
import type { InvoiceProblem } from "../data/invoice";
import { useInvoiceModelChosen } from "../data/invoice-models";
import { mySpoolsAddress } from "../data/remembered-search";
import { useNarrow } from "../data/use-narrow";
import { ProductName } from "../frame";
import { useFilamentCapabilities } from "../host";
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

const DOCUMENTS = ".pdf,.eml,application/pdf,message/rfc822";
const PARSERS = "Choose a Bambu Lab or Prusa invoice PDF or a saved Bambu Lab order email (.eml).";

/** What was dropped or chosen, when it is not one file. Size and kind are the service's to judge. */
function notOneFile(files: ArrayLike<File>, hasFolder: boolean, allowAi: boolean): string | null {
  if (hasFolder || files.length !== 1) return allowAi ? "Choose one invoice PDF, image or saved .eml." : PARSERS;
  return files[0]?.size ? null : "This file is empty.";
}

/** 01 Document (Figma 729:202, 729:203): one purchase document. */
export function Choose({ onFile }: { onFile: (file: File) => void }) {
  const narrow = useNarrow();
  const allowAi = useFilamentCapabilities().invoiceAi;
  const chosen = useInvoiceModelChosen(allowAi);
  const detail = allowAi ? "One PDF, image or .eml file" : "One PDF or .eml file";
  const prompt = allowAi ? "Choose a file or take a photo" : "Choose a file";
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-choose">
          <p className="invoice-eyebrow">01 / Document</p>
          <h2 id="invoice-choose">Choose one purchase document</h2>
          <DropZone
            label="Invoice file"
            accept={allowAi ? `${DOCUMENTS},image/*` : DOCUMENTS}
            prompt={narrow ? prompt : "Drop your invoice here"}
            detail={detail}
            release={["Release to read", detail]}
            check={(files, folder) => notOneFile(files, folder, allowAi)}
            onSelect={onFile}
          />
          <p className="invoice-note">
            {allowAi ? (
              <>
                Photos and documents that aren’t recognized are read with AI,{" "}
                {chosen === false
                  ? "once you choose a model in Settings → Filament."
                  : "using the models you chose in Settings → Filament."}{" "}
              </>
            ) : null}
            The invoice itself is never saved or logged.
          </p>
          <div className="invoice-actions">
            <Cancel />
          </div>
        </section>
      }
      context={
        <section className="invoice-card" aria-labelledby="invoice-how">
          <h2 id="invoice-how">How it’s read</h2>
          {allowAi ? <ModelInfo chosen={chosen} /> : <p>{PARSERS}</p>}
        </section>
      }
    />
  );
}

/** How a file is read, and whether a model is chosen for the files no parser reads (Figma 729:202, 1037:37387). */
function ModelInfo({ chosen }: { chosen: boolean | null }) {
  return (
    <>
      <p>
        Bambu Lab and Prusa invoices use vendor parsers first, without AI. Photos and unrecognized documents are read
        with AI.
      </p>
      {chosen === null ? null : (
        <p>{chosen ? "A model is chosen for reading invoices." : "No model chosen for reading invoices yet."}</p>
      )}
      <a className="text-link" href={settingsPath("filament")}>
        {chosen === false ? "Choose a model" : "Invoice reading settings"}
      </a>
    </>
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

const problems: Record<InvoiceProblem["code"], [string, string, string?]> = {
  no_parser: ["We couldn’t read this file", PARSERS],
  unreadable: [
    "We couldn’t read this file",
    "Choose an unlocked PDF, a readable image or a complete .eml export.",
    "Choose an unlocked PDF or a complete .eml export.",
  ],
  too_large: [
    "File exceeds the upload limit",
    "Use a smaller image or the original invoice PDF. No spools were added.",
    "Choose a file no larger than 16 MB. No spools were added.",
  ],
  not_supported: [
    "Choose one supported file",
    "Use one invoice PDF, image or saved .eml. Outlook .msg, links and multiple files aren’t supported.",
    PARSERS,
  ],
  failed: ["The file wasn’t read", "Couldn’t reach the filament service. Try again.", "Try again."],
};

/** Try another document (Figma 729:208–729:215): why, and how to recover. */
export function Problem({ problem, onAgain }: { problem: InvoiceProblem; onAgain: () => void }) {
  const { invoiceAi } = useFilamentCapabilities();
  const [title, recovery, parserOnly] = problems[problem.code];
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-problem">
          <p className="invoice-eyebrow">Try another document</p>
          <h2 id="invoice-problem">{title}</h2>
          <p role="alert" data-error={problem.code}>
            {!invoiceAi && parserOnly ? parserOnly : recovery}
          </p>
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
      <p>
        <ProductName /> does not keep or log the invoice.
      </p>
    </section>
  );
}
