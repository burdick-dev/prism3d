export const recoveryActions = [
  "refill_resume",
  "fixed_resume",
  "extruded_continue",
  "retry_feeding",
  "retry_fixed",
  "continue_feeding",
] as const;

export type RecoveryAction = (typeof recoveryActions)[number];
export type RecoveryOffer = { state: "offered"; code: string; offer: string; actions: RecoveryAction[] };
export type RecoveryAttempt = { code: string; offer: string; action: RecoveryAction };
type Outcome = "pending" | "not_confirmed" | "resumed" | "changed" | "rejected";
type Receipt = RecoveryAttempt & { state: Outcome };

export type RecoveryView =
  | RecoveryOffer
  | (RecoveryAttempt & { state: Outcome | "sending" | "stale" })
  | { state: "unavailable" | "ineligible" };

export const unavailable = { state: "unavailable" } as const;
const ineligible = { state: "ineligible" } as const;

export function isPrintError(code?: string): code is string {
  return /^[0-9A-F]{4}-[0-9A-F]{4}$/.test(code ?? "");
}

export function isRecoveryAction(value: unknown): value is RecoveryAction {
  return recoveryActions.some((action) => value === action);
}

function decode(value: unknown): RecoveryOffer | Receipt | typeof unavailable {
  if (typeof value !== "object" || value === null) throw new Error("Invalid recovery state");
  const { state, offer, code, actions, action } = value as Record<string, unknown>;
  if (state === "unavailable") return unavailable;
  const identity = readIdentity(offer, code);
  if (state === "offered" && Array.isArray(actions)) {
    return { state, ...identity, actions: recoveryActions.filter((each) => actions.includes(each)) };
  }
  if (isReceipt(state) && isRecoveryAction(action)) return { state, ...identity, action };
  throw new Error("Invalid recovery outcome");
}

function readIdentity(offer: unknown, code: unknown) {
  if (typeof offer !== "string" || !offer || typeof code !== "string" || !isPrintError(code)) {
    throw new Error("Invalid recovery offer");
  }
  return { offer, code };
}

function isReceipt(state: unknown): state is Outcome {
  return (
    state === "pending" ||
    state === "not_confirmed" ||
    state === "resumed" ||
    state === "changed" ||
    state === "rejected"
  );
}

const url = (id: string) => `/api/printers/${encodeURIComponent(id)}/recovery`;
const headers = { Accept: "application/json" };
const forbidden = (status: number) => status === 401 || status === 403;

export async function readRecovery(id: string, signal?: AbortSignal, refresh = false) {
  const response = await fetch(`${url(id)}${refresh ? "?refresh=true" : ""}`, {
    headers,
    credentials: "same-origin",
    cache: "no-store",
    ...(signal === undefined ? {} : { signal }),
  });
  if (forbidden(response.status)) return ineligible;
  if (!response.ok) throw new Error("Could not read recovery status");
  return decode(await response.json());
}

export async function sendRecovery(id: string, attempt: RecoveryAttempt): Promise<RecoveryView> {
  const { offer, action } = attempt;
  try {
    const response = await fetch(url(id), {
      method: "POST",
      headers: { ...headers, "Content-Type": "application/json" },
      credentials: "same-origin",
      body: JSON.stringify({ offer, action }),
    });
    if (forbidden(response.status)) return ineligible;
    if (response.status === 409) return { ...attempt, state: "stale" };
    if (response.ok) {
      const result = decode(await response.json());
      if (isReceiptFor(result, attempt)) return result;
    }
  } catch {
    // The request may have reached the printer even if Prism3D did not get a usable reply.
  }
  return { ...attempt, state: "not_confirmed" };
}

function isReceiptFor(result: ReturnType<typeof decode>, attempt: RecoveryAttempt): result is Receipt {
  return (
    "action" in result &&
    result.offer === attempt.offer &&
    result.code === attempt.code &&
    result.action === attempt.action
  );
}
