// Adding spools from an invoice (ADR 0026): the filament service reads one file and answers what it
// would add, storing nothing. See docs/development/README.md for the answer's fields.
import { loginPath } from "../../sign-in/flow";
import { SignedOut } from "./catalog";

/** The service's largest file, 16 MiB. */
export const MAX_INVOICE_BYTES = 16 * 1024 * 1024;

/** A catalog color as the review offers it. */
export type InvoiceColor = {
  id: string;
  filament_id: string;
  brand: string;
  filament: string;
  material: string | null;
  color: string | null;
  hex: string | null;
};

export type InvoiceMatch =
  | { kind: "matched"; color: InvoiceColor }
  | { kind: "unmatched"; candidates: InvoiceColor[] }
  | { kind: "bundle"; candidates: InvoiceColor[] }
  | { kind: "not_filament" };

export type InvoiceLine = {
  name: string;
  detail: string | null;
  sku: string | null;
  quantity: number;
  /** Spools in one of what the line counts; null for a bundle that does not say. */
  pack: number | null;
  spools: number | null;
  /** After the line's promotions, before tax and shipping. */
  total: number;
  price_each: number | null;
  gift: boolean;
  bought_as: "refill" | "spool" | null;
  net_grams: number | null;
  color: string | null;
  code: string | null;
  match: InvoiceMatch;
};

export type InvoiceReview = {
  /** The parser that read the file; null when the person's model read it. */
  vendor: "bambu_lab" | "prusa" | null;
  order: { seller: string; order_number: string | null; bought_on: string | null; currency: string | null };
  lines: InvoiceLine[];
  spools: number;
  total: number;
  /** Spools already added from the same seller and order number. */
  repeat: { added_on: string; spools: number } | null;
};

export type FileKind = "pdf" | "email" | "image";

/** Why a file gave no review: the service's code, or `failed` when the service could not be asked. */
export type InvoiceProblem =
  | { code: "too_large" | "not_supported" | "unreadable" | "failed"; error: string }
  | { code: "no_parser"; kind: FileKind; error: string };

export type InvoiceReading = { ok: true; review: InvoiceReview } | { ok: false; problem: InvoiceProblem };

const failed: InvoiceProblem = { code: "failed", error: "The file could not be sent. Try again." };

const codes = ["too_large", "not_supported", "unreadable", "no_parser"];

/** Sends `file` to be read. Nothing is stored; the answer is the review, or why there is none. */
export async function readInvoice(file: Blob, signal?: AbortSignal): Promise<InvoiceReading> {
  let response: Response;
  try {
    response = await fetch("/api/filament/invoices/review", {
      method: "POST",
      credentials: "same-origin",
      headers: { Accept: "application/json", "Content-Type": "application/octet-stream" },
      body: file,
      signal,
    });
  } catch (error) {
    if (signal?.aborted) throw error;
    return { ok: false, problem: failed };
  }
  if (response.status === 401) {
    window.location.assign(loginPath(window.location.pathname + window.location.search));
    throw new SignedOut("/api/filament/invoices/review");
  }
  const answer = await response.json().catch(() => null);
  if (response.ok && answer) return { ok: true, review: answer as InvoiceReview };
  const refused = answer as InvoiceProblem | null;
  return { ok: false, problem: refused && codes.includes(refused.code) ? refused : failed };
}

/** Bought-on and added-on dates as the review shows them, such as "18 Dec 2026". */
export function dayOf(iso: string): string {
  const [year, month, day] = iso.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, day)).toLocaleDateString("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  });
}

/** `value` in `currency`, such as "USD 72.00", or the bare amount when the currency is unknown. */
export function money(value: number, currency: string | null): string {
  const amount = value.toFixed(2);
  return currency ? `${currency} ${amount}` : amount;
}
