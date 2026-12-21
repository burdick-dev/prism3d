// The AI reader's order (ADR 0026): the preferred model reads the file; only when it fails, and
// the person has a backup, the backup reads it. A model that read the file and found no purchase is
// not a failure, and the backup is not asked.
import { readProviders } from "../../settings/ai-providers/api";
import { type AiAnswer, type AiFailure, readWithAi, reviewFound } from "../data/ai-reading";
import type { InvoiceProblem, InvoiceReview } from "../data/invoice";

/** Why no model gave a review. */
export type AiOutcome =
  | { kind: "no_provider" }
  | { kind: "no_model" }
  | { kind: "nothing"; code: "no_purchase" | "no_items" }
  | { kind: "one"; failure: AiFailure }
  | { kind: "both"; preferred: AiFailure; backup: AiFailure };

export type AiResult =
  | { kind: "review"; review: InvoiceReview; note: string | null }
  | { kind: "failed"; outcome: AiOutcome }
  | { kind: "problem"; problem: InvoiceProblem };

/** The note on a review the backup read. */
export const backupNote = (preferred: AiFailure) =>
  `Read with your backup model. Your preferred model failed: ${preferred.error}`;

/** What `answer` comes to, a review once the filament service has reviewed what was found. */
async function resultOf(answer: AiAnswer, note: string | null, signal: AbortSignal): Promise<AiResult> {
  switch (answer.kind) {
    case "found": {
      const reading = await reviewFound(answer.found, signal);
      return reading.ok
        ? { kind: "review", review: reading.review, note }
        : { kind: "problem", problem: reading.problem };
    }
    case "failed":
      return { kind: "failed", outcome: { kind: "one", failure: answer.failure } };
    case "no_model": {
      // A connection may have been removed since upload. Only offer setup when the list confirms it.
      const providers = await readProviders(signal);
      const empty = providers.ok && providers.data.providers.length === 0;
      return { kind: "failed", outcome: empty ? { kind: "no_provider" } : answer };
    }
    case "problem":
      return answer;
    default:
      return { kind: "failed", outcome: answer };
  }
}

/** The backup's reading, after the preferred model failed with `preferred`. */
async function backupResult(preferred: AiFailure, file: Blob, signal: AbortSignal): Promise<AiResult> {
  const answer = await readWithAi(file, "backup", signal);
  // A backup removed while the preferred model read leaves only the preferred model's failure.
  if (answer.kind === "no_model") return { kind: "failed", outcome: { kind: "one", failure: preferred } };
  if (answer.kind !== "failed") return resultOf(answer, backupNote(preferred), signal);
  return { kind: "failed", outcome: { kind: "both", preferred, backup: answer.failure } };
}

/**
 * Reads `file` with the person's models. `onBackup` is told why the preferred model failed when the
 * backup starts reading. A cancelled read throws.
 */
export async function readWithModels(
  file: Blob,
  signal: AbortSignal,
  onBackup: (preferred: AiFailure) => void,
): Promise<AiResult> {
  const answer = await readWithAi(file, "preferred", signal);
  if (answer.kind !== "failed" || !answer.failure.backup) return resultOf(answer, null, signal);
  onBackup(answer.failure);
  return backupResult(answer.failure, file, signal);
}
