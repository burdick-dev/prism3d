import { useEffect, useRef, useState } from "react";
import { type InvoiceProblem, type InvoiceReview, MAX_INVOICE_BYTES, readInvoice } from "../data/invoice";
import { useArrivalFocus } from "../data/location";
import { Choose, NoParser, Problem, Reading } from "./intake";
import { Review } from "./review";
import "./invoice.css";

export const ADD_FROM_INVOICE = "/filament/invoice";

type Step =
  | { kind: "choose" }
  | { kind: "reading"; name: string }
  | { kind: "problem"; problem: InvoiceProblem }
  | { kind: "review"; name: string; review: InvoiceReview };

const tooLarge: InvoiceProblem = { code: "too_large", error: "The file is larger than 16 MB." };

/**
 * Add from invoice (#361, Figma 729:202–729:241): one purchase document is read by the filament
 * service and reviewed. Nothing is stored: the file is sent once and never kept, and the review
 * only shows what an import would add.
 */
export function AddFromInvoice() {
  const [step, setStep] = useState<Step>({ kind: "choose" });
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const reading = useRef<AbortController | null>(null);
  useEffect(() => () => reading.current?.abort(), []);

  function show(next: Step) {
    setStep(next);
    heading.current?.focus();
  }

  async function read(file: File) {
    reading.current?.abort();
    if (file.size > MAX_INVOICE_BYTES) return show({ kind: "problem", problem: tooLarge });
    const mine = new AbortController();
    reading.current = mine;
    show({ kind: "reading", name: file.name });
    try {
      const answer = await readInvoice(file, mine.signal);
      if (mine.signal.aborted) return;
      show(
        answer.ok
          ? { kind: "review", name: file.name, review: answer.review }
          : { kind: "problem", problem: answer.problem },
      );
    } catch {
      // Cancelled, or sent to sign-in.
    }
  }

  function cancel() {
    reading.current?.abort();
    show({ kind: "choose" });
  }

  const again = () => show({ kind: "choose" });
  return (
    <div className="add-from-invoice">
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          {step.kind === "review" ? "Review purchase" : "Add from invoice"}
        </h1>
      </header>
      {step.kind === "choose" ? <Choose onFile={(file) => void read(file)} /> : null}
      {step.kind === "reading" ? <Reading name={step.name} onCancel={cancel} /> : null}
      {step.kind === "problem" && step.problem.code === "no_parser" ? (
        <NoParser kind={step.problem.kind} onAgain={again} />
      ) : null}
      {step.kind === "problem" && step.problem.code !== "no_parser" ? (
        <Problem problem={step.problem} onAgain={again} />
      ) : null}
      {step.kind === "review" ? <Review name={step.name} review={step.review} onAgain={again} /> : null}
    </div>
  );
}
