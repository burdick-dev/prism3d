import { type AiAnswer, type AiFailure, readWithAi, reviewFound } from "../data/ai-reading";
import type { FileKind, InvoiceProblem, InvoiceReview } from "../data/invoice";

export type AiOutcome =
  | { kind: "no_provider" }
  | { kind: "no_model" }
  | { kind: "nothing"; code: "no_purchase" | "no_items" }
  | { kind: "one"; failure: AiFailure }
  | { kind: "both"; preferred: AiFailure; backup: AiFailure };

export type Review = { kind: "review"; name: string; review: InvoiceReview; note: string | null };

export type IntakeStep =
  | { kind: "choose" }
  | { kind: "reading"; name: string }
  | { kind: "problem"; problem: InvoiceProblem }
  | Review
  | { kind: "ai-reading"; name: string; file: FileKind; backup: AiFailure | null }
  | { kind: "ai-failed"; file: FileKind; outcome: AiOutcome };

export const unsent: InvoiceProblem = { code: "failed", error: "The file could not be sent. Try again." };
export const oversized: IntakeStep = {
  kind: "problem",
  problem: { code: "too_large", error: "The file is larger than 16 MB." },
};

type AiInput = {
  blob: File;
  file: FileKind;
  signal: AbortSignal;
  onBackup: (failure: AiFailure) => void;
  noProviders: () => Promise<boolean>;
};

/** A parser gets first refusal. Only a failed preferred model, not an empty reading, tries the backup. */
export async function readWithModels(input: AiInput): Promise<IntakeStep> {
  const { blob, signal, onBackup } = input;
  const answer = await readWithAi(blob, "preferred", signal);
  signal.throwIfAborted();
  if (answer.kind !== "failed" || !answer.failure.backup) return resultOf(answer, null, input);

  const preferred = answer.failure;
  onBackup(preferred);
  const backup = await readWithAi(blob, "backup", signal);
  signal.throwIfAborted();
  // The backup may have been removed while the preferred model was reading.
  if (backup.kind === "no_model") return failed(input.file, { kind: "one", failure: preferred });
  if (backup.kind === "failed") return failed(input.file, { kind: "both", preferred, backup: backup.failure });
  return resultOf(backup, `Read with your backup model. Your preferred model failed: ${preferred.error}`, input);
}

const failed = (file: FileKind, outcome: AiOutcome): IntakeStep => ({ kind: "ai-failed", file, outcome });

async function resultOf(
  answer: AiAnswer,
  note: string | null,
  { blob, file, signal, noProviders }: AiInput,
): Promise<IntakeStep> {
  if (answer.kind === "found") {
    const reading = await reviewFound(answer.found, signal);
    return reading.ok
      ? { kind: "review", name: blob.name, review: reading.review, note }
      : { kind: "problem", problem: reading.problem };
  }
  if (answer.kind === "failed") return failed(file, { kind: "one", failure: answer.failure });
  if (answer.kind === "no_model") return failed(file, (await noProviders()) ? { kind: "no_provider" } : answer);
  if (answer.kind === "nothing") return failed(file, answer);
  return answer satisfies Extract<AiAnswer, { kind: "problem" }>;
}
