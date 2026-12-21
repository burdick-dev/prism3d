// Reading an invoice no parser reads with the person's own model (ADR 0026, ADR 0027): the page
// sends the file to the host, which asks the preferred or backup model, and takes what the model
// found to the filament service's review. See docs/development/README.md for the fields.
import { loginPath } from "../../sign-in/flow";
import { SignedOut } from "./catalog";
import type { InvoiceProblem, InvoiceReading, InvoiceReview } from "./invoice";

export type AiRole = "preferred" | "backup";

/** Why a model did not read the file, and whether the person has a backup left to try. */
export type AiFailure = { code: string; error: string; backup: boolean };

/** What asking one model came to. */
export type AiAnswer =
  | { kind: "found"; found: unknown }
  | { kind: "nothing"; code: "no_purchase" | "no_items" }
  | { kind: "no_model" }
  | { kind: "failed"; failure: AiFailure }
  | { kind: "problem"; problem: InvoiceProblem };

const READ = "/api/ai/invoices/read";
const REVIEW_FOUND = "/api/filament/invoices/review/found";

const unsent: InvoiceProblem = { code: "failed", error: "The file could not be sent. Try again." };
const fileCodes = ["too_large", "not_supported", "unreadable"];

type Body = { code?: string; error?: string; backup?: boolean; found?: unknown } | null;

/** `request` sent, or null when nothing answered; a cancelled request throws. */
async function sent(url: string, init: RequestInit, signal: AbortSignal): Promise<Response | null> {
  try {
    return await fetch(url, { ...init, method: "POST", credentials: "same-origin", signal });
  } catch (error) {
    if (signal.aborted) throw error;
    return null;
  }
}

/** Sends a signed-out caller to sign in, returning here. */
function signIn(url: string): never {
  window.location.assign(loginPath(window.location.pathname + window.location.search));
  throw new SignedOut(url);
}

const answers: Record<number, (body: NonNullable<Body>) => AiAnswer | null> = {
  200: (body) => ("found" in body ? { kind: "found", found: body.found } : null),
  409: (body) => (body.code === "no_model" ? { kind: "no_model" } : null),
  422: (body) => refusedFile(body),
  502: (body) => ({
    kind: "failed",
    failure: { code: body.code ?? "provider_error", error: body.error ?? "", backup: body.backup === true },
  }),
};

function refusedFile(body: NonNullable<Body>): AiAnswer | null {
  if (body.code === "no_purchase" || body.code === "no_items") return { kind: "nothing", code: body.code };
  return fileCodes.includes(body.code ?? "") ? { kind: "problem", problem: body as InvoiceProblem } : null;
}

/** Asks the person's `role` model to read `file`. */
export async function readWithAi(file: Blob, role: AiRole, signal: AbortSignal): Promise<AiAnswer> {
  const url = `${READ}?model=${role}`;
  const headers = { Accept: "application/json", "Content-Type": "application/octet-stream" };
  const response = await sent(url, { headers, body: file }, signal);
  if (response?.status === 401) signIn(url);
  const body: Body = response ? await response.json().catch(() => null) : null;
  const answer = response && body ? answers[response.status]?.(body) : null;
  return answer ?? { kind: "problem", problem: unsent };
}

/** The filament service's review of what a model found. */
export async function reviewFound(found: unknown, signal: AbortSignal): Promise<InvoiceReading> {
  const headers = { Accept: "application/json", "Content-Type": "application/json" };
  const response = await sent(REVIEW_FOUND, { headers, body: JSON.stringify(found) }, signal);
  if (response?.status === 401) signIn(REVIEW_FOUND);
  const body = response?.ok ? await response.json().catch(() => null) : null;
  return body ? { ok: true, review: body as InvoiceReview } : { ok: false, problem: unsent };
}
