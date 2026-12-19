import { type ReactNode, useEffect, useRef, useState } from "react";
import {
  type InvoiceProblem,
  type InvoiceReading,
  type InvoiceReview,
  MAX_INVOICE_BYTES,
  readInvoice,
} from "../data/invoice";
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

type Actions = {
  onFile: (file: File) => void;
  onCancel: () => void;
  onAgain: () => void;
  onTitle: (title: string | null) => void;
};

const tooLarge: InvoiceProblem = { code: "too_large", error: "The file is larger than 16 MB." };

function answerStep(answer: InvoiceReading, name: string): Step {
  return answer.ok ? { kind: "review", name, review: answer.review } : { kind: "problem", problem: answer.problem };
}

/** What reading the file comes to, or null when it was cancelled or sent to sign-in. */
async function stepFor(file: File, signal: AbortSignal): Promise<Step | null> {
  try {
    return answerStep(await readInvoice(file, signal), file.name);
  } catch {
    return null;
  }
}

function ProblemView({ problem, onAgain }: { problem: InvoiceProblem; onAgain: () => void }) {
  return problem.code === "no_parser" ? (
    <NoParser kind={problem.kind} onAgain={onAgain} />
  ) : (
    <Problem problem={problem} onAgain={onAgain} />
  );
}

type Views = { [K in Step["kind"]]: (step: Extract<Step, { kind: K }>, actions: Actions) => ReactNode };

const views: Views = {
  choose: (_, { onFile }) => <Choose onFile={onFile} />,
  reading: (step, { onCancel }) => <Reading name={step.name} onCancel={onCancel} />,
  problem: (step, { onAgain }) => <ProblemView problem={step.problem} onAgain={onAgain} />,
  review: (step, { onAgain, onTitle }) => (
    <Review name={step.name} review={step.review} onAgain={onAgain} onTitle={onTitle} />
  ),
};

function StepView({ step, actions }: { step: Step; actions: Actions }) {
  const view = views[step.kind] as (step: Step, actions: Actions) => ReactNode;
  return view(step, actions);
}

const stepTitle = (step: Step) => (step.kind === "review" ? "Review purchase" : "Add from invoice");

/**
 * Add from invoice (#361, Figma 729:202–729:241): one purchase document is read by the filament
 * service and reviewed. Nothing is stored: the file is sent once and never kept, and the review
 * only shows what an import would add.
 */
export function AddFromInvoice() {
  const [step, setStep] = useState<Step>({ kind: "choose" });
  // A screen the review opens names the page; null is the step's own title.
  const [title, setTitle] = useState<string | null>(null);
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const reading = useRef<AbortController | null>(null);
  useEffect(() => () => reading.current?.abort(), []);

  function show(next: Step) {
    setStep(next);
    retitle(null);
  }

  function retitle(next: string | null) {
    setTitle(next);
    heading.current?.focus();
  }

  function restart() {
    reading.current?.abort();
    reading.current = new AbortController();
    return reading.current.signal;
  }

  async function read(file: File) {
    const signal = restart();
    if (file.size > MAX_INVOICE_BYTES) return show({ kind: "problem", problem: tooLarge });
    show({ kind: "reading", name: file.name });
    const next = await stepFor(file, signal);
    if (next && !signal.aborted) show(next);
  }

  const actions: Actions = {
    onFile: (file) => void read(file),
    onCancel: () => {
      reading.current?.abort();
      show({ kind: "choose" });
    },
    onAgain: () => show({ kind: "choose" }),
    onTitle: retitle,
  };
  return (
    <div className="add-from-invoice">
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          {title ?? stepTitle(step)}
        </h1>
      </header>
      <StepView step={step} actions={actions} />
    </div>
  );
}
