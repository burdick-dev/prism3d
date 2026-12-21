import { type ReactNode, useEffect, useRef, useState } from "react";
import type { AiFailure } from "../data/ai-reading";
import {
  type FileKind,
  type InvoiceProblem,
  type InvoiceReading,
  type InvoiceReview,
  MAX_INVOICE_BYTES,
  readInvoice,
} from "../data/invoice";
import { useArrivalFocus } from "../data/location";
import { useFilamentCapabilities } from "../host";
import { AiFailed, failedScreen } from "./ai-failed";
import { type AiOutcome, type AiResult, readWithModels } from "./ai-flow";
import { AiReading } from "./ai-screens";
import { Choose, Problem, Reading } from "./intake";
import { Review } from "./review";
import "./invoice.css";

export const ADD_FROM_INVOICE = "/filament/invoice";

type Step =
  | { kind: "choose" }
  | { kind: "reading"; name: string }
  | { kind: "problem"; problem: InvoiceProblem }
  | { kind: "review"; name: string; review: InvoiceReview; note: string | null }
  | { kind: "ai-reading"; name: string; file: FileKind; backup: AiFailure | null }
  | { kind: "ai-failed"; file: FileKind; outcome: AiOutcome };

type Actions = {
  onFile: (file: File) => void;
  onCancel: () => void;
  onAgain: () => void;
  onRetry: () => void;
  onTitle: (title: string | null) => void;
};

const tooLarge: InvoiceProblem = { code: "too_large", error: "The file is larger than 16 MB." };

/** The step a parser's reading leads to; a file no parser reads goes on to the person's models. */
function parsedStep(answer: InvoiceReading, name: string, allowAi: boolean): Step {
  if (answer.ok) return { kind: "review", name, review: answer.review, note: null };
  const { problem } = answer;
  return allowAi && problem.code === "no_parser"
    ? { kind: "ai-reading", name, file: problem.kind, backup: null }
    : { kind: "problem", problem };
}

function aiStep(result: AiResult, name: string, file: FileKind): Step {
  switch (result.kind) {
    case "review":
      return { kind: "review", name, review: result.review, note: result.note };
    case "failed":
      return { kind: "ai-failed", file, outcome: result.outcome };
    default:
      return { kind: "problem", problem: result.problem };
  }
}

/** `run`'s answer, or null when it was cancelled or sent to sign-in. */
async function settled<T>(run: () => Promise<T>): Promise<T | null> {
  try {
    return await run();
  } catch {
    return null;
  }
}

type Views = { [K in Step["kind"]]: (step: Extract<Step, { kind: K }>, actions: Actions) => ReactNode };

const views: Views = {
  choose: (_, { onFile }) => <Choose onFile={onFile} />,
  reading: (step, { onCancel }) => <Reading name={step.name} onCancel={onCancel} />,
  problem: (step, { onAgain }) => <Problem problem={step.problem} onAgain={onAgain} />,
  review: (step, { onAgain, onTitle }) => (
    <Review name={step.name} review={step.review} note={step.note} onAgain={onAgain} onTitle={onTitle} />
  ),
  "ai-reading": (step, { onCancel }) => <AiReading {...step} onStop={onCancel} />,
  "ai-failed": (step, actions) => <AiFailed screen={failedScreen(step.file, step.outcome, actions)} />,
};

function StepView({ step, actions }: { step: Step; actions: Actions }) {
  const view = views[step.kind] as (step: Step, actions: Actions) => ReactNode;
  return view(step, actions);
}

const noActions = { onAgain: () => {}, onRetry: () => {} };

function stepTitle(step: Step) {
  if (step.kind === "review") return "Review purchase";
  if (step.kind === "ai-reading") return "Reading your invoice";
  if (step.kind === "ai-failed") return failedScreen(step.file, step.outcome, noActions).heading;
  return "Add from invoice";
}

/**
 * Add from invoice (#361, Figma 729:202–729:241 and the AI reader's frames): one purchase document
 * is read by the filament service's parsers, or else by the person's own models, and reviewed.
 * Nothing is stored: the file is never kept, and the review only shows what an import would add.
 */
export function AddFromInvoice() {
  // A trip to Settings can put this page in the back/forward cache without unmounting React.
  // Drop the entire import (including the retry file) and start fresh on return.
  const [away, setAway] = useState(false);
  useEffect(() => {
    const hide = () => setAway(true);
    const restore = () => setAway(false);
    window.addEventListener("pagehide", hide);
    window.addEventListener("pageshow", restore);
    return () => {
      window.removeEventListener("pagehide", hide);
      window.removeEventListener("pageshow", restore);
    };
  }, []);
  return away ? null : <InvoiceVisit />;
}

function InvoiceVisit() {
  const allowAi = useFilamentCapabilities().invoiceAi;
  const [step, setStep] = useState<Step>({ kind: "choose" });
  // A screen the review opens names the page; null is the step's own title.
  const [title, setTitle] = useState<string | null>(null);
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const reading = useRef<AbortController | null>(null);
  // The file being read, kept only while this page is open, to try its model again.
  const file = useRef<{ blob: File; kind: FileKind } | null>(null);
  useEffect(() => () => reading.current?.abort(), []);

  function show(next: Step) {
    setStep(next);
    retitle(null);
  }

  function retitle(next: string | null) {
    setTitle(next);
    heading.current?.focus();
  }

  /** Back to choosing a file; the one being read is let go. */
  function again() {
    file.current = null;
    show({ kind: "choose" });
  }

  function restart() {
    reading.current?.abort();
    reading.current = new AbortController();
    return reading.current.signal;
  }

  async function read(blob: File) {
    const signal = restart();
    if (blob.size > MAX_INVOICE_BYTES) return show({ kind: "problem", problem: tooLarge });
    show({ kind: "reading", name: blob.name });
    const next = await settled(async () => parsedStep(await readInvoice(blob, signal), blob.name, allowAi));
    if (!next || signal.aborted) return;
    if (next.kind !== "ai-reading") return show(next);
    file.current = { blob, kind: next.file };
    await readWithAi(signal);
  }

  async function readWithAi(signal: AbortSignal) {
    if (!file.current) return;
    const { blob, kind } = file.current;
    show({ kind: "ai-reading", name: blob.name, file: kind, backup: null });
    const onBackup = (backup: AiFailure) => {
      if (!signal.aborted) show({ kind: "ai-reading", name: blob.name, file: kind, backup });
    };
    const result = await settled(() => readWithModels(blob, signal, onBackup));
    if (result && !signal.aborted) show(aiStep(result, blob.name, kind));
  }

  const actions: Actions = {
    onFile: (blob) => void read(blob),
    onCancel: () => {
      reading.current?.abort();
      again();
    },
    onAgain: () => again(),
    onRetry: () => void readWithAi(restart()),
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
