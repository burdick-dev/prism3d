import { type Mutation, type RequestContext, runtimeFor } from "@prism3d/shared/runtime";
import { affected, filament } from "../data/changes";
import { SignedOut } from "../data/errors";
import { answer } from "../data/request";
import { confirmedImport, type Imported, type Purchase } from "./purchase";

type Save = { purchase: Purchase; signal: AbortSignal; spoolCount: number };
type SaveOutcome =
  | { kind: "confirmed"; imported: Imported }
  | { kind: "refused"; error: string }
  | { kind: "unconfirmed" };

function refusal(body: unknown) {
  return typeof body === "object" && body !== null && "error" in body && typeof body.error === "string"
    ? body.error
    : "The change could not be saved. Try again.";
}

async function write({ purchase, signal, spoolCount }: Save, context: RequestContext): Promise<SaveOutcome> {
  try {
    const response = await answer(
      "/api/filament/invoices/import",
      {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        signal,
        body: JSON.stringify(purchase),
      },
      context,
    );
    const body: unknown = await response.json().catch(() => null);
    if ([404, 409, 422].includes(response.status)) return { kind: "refused", error: refusal(body) };
    if (response.ok && confirmedImport(body, spoolCount)) return { kind: "confirmed", imported: body };
    return { kind: "unconfirmed" };
  } catch (error) {
    if (error instanceof SignedOut) throw error;
    return { kind: "unconfirmed" };
  }
}

const importInvoice: Mutation<Save, SaveOutcome> = {
  owner: filament,
  record: ({ purchase }) => ["invoice purchase", purchase.order.seller, purchase.order.order_number],
  write,
  effects(outcome, _, cache) {
    // Without a receipt the operation may still have reached the service. Make the lists ready to check.
    if (outcome.kind !== "refused") cache.invalidate(...affected("spools", null));
  },
};

export function storePurchase(purchase: Purchase, spoolCount: number, signal: AbortSignal) {
  return runtimeFor(document).mutate(importInvoice, { purchase, signal, spoolCount });
}
