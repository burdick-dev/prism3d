import type { DataOwner, Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import type { RecoveryTarget } from "./job-display";

const actions = [
  "refill_resume",
  "fixed_resume",
  "extruded_continue",
  "retry_feeding",
  "retry_fixed",
  "continue_feeding",
] as const;
export type RecoveryAction = (typeof actions)[number];
export type RecoveryOffer = { state: "offered"; code: string; offer: string; actions: readonly RecoveryAction[] };
export type RecoveryAttempt = { code: string; offer: string; action: RecoveryAction };
type Outcome = "pending" | "not_confirmed" | "resumed" | "changed" | "rejected";
type Receipt = RecoveryAttempt & { state: Outcome };

export type RecoveryView =
  | RecoveryOffer
  | (RecoveryAttempt & { state: Outcome | "sending" | "stale" })
  | { state: "unavailable" | "ineligible" };

export const unavailable = { state: "unavailable" } as const;
export const ineligible = { state: "ineligible" } as const;
const headers = { Accept: "application/json" };
const owner: DataOwner = { id: "printers" };
const path = ({ id }: RecoveryTarget) => `${encodeURIComponent(id)}/recovery`;
const forbidden = (status: number) => status === 401 || status === 403;

export function isPrintError(code?: string): code is string {
  return /^[0-9A-F]{4}-[0-9A-F]{4}$/.test(code ?? "");
}

function isAction(value: unknown): value is RecoveryAction {
  return actions.some((action) => value === action);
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

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function decode(value: unknown): RecoveryOffer | Receipt | typeof unavailable {
  if (!object(value)) throw new Error("Invalid recovery state");
  const { state, offer, code, actions: offered, action } = value;
  if (state === "unavailable") return unavailable;
  if (typeof offer !== "string" || !offer || typeof code !== "string" || !isPrintError(code)) {
    throw new Error("Invalid recovery offer");
  }
  if (state === "offered" && Array.isArray(offered)) {
    return { state, offer, code, actions: actions.filter((each) => offered.includes(each)) };
  }
  if (isReceipt(state) && isAction(action)) return { state, offer, code, action };
  throw new Error("Invalid recovery outcome");
}

async function readRecovery(target: RecoveryTarget, context: RequestContext, refresh = false) {
  const response = await context.request(`${path(target)}${refresh ? "?refresh=true" : ""}`, { headers });
  if (forbidden(response.status)) return ineligible;
  if (!response.ok) throw new Error("Could not read recovery status");
  return decode(await response.json());
}

export function recoveryResource(target: RecoveryTarget): Resource<RecoveryView> {
  return {
    owner,
    key: ["recovery", target.id, target.job],
    staleTime: 2_000,
    read: (context) => readRecovery(target, context),
  };
}

type Send = { target: RecoveryTarget; attempt: RecoveryAttempt; stillCurrent: () => boolean };
async function submitRecovery({ target, attempt, stillCurrent }: Send, context: RequestContext): Promise<RecoveryView> {
  if (!stillCurrent()) return { ...attempt, state: "stale" };
  const { offer, action } = attempt;
  try {
    const response = await context.request(path(target), {
      method: "POST",
      headers: { ...headers, "Content-Type": "application/json" },
      body: JSON.stringify({ offer, action }),
    });
    if (forbidden(response.status)) return ineligible;
    if (response.status === 409) return { ...attempt, state: "stale" };
    if (response.ok) {
      const result = decode(await response.json());
      if ("action" in result && matchesAttempt(attempt, result)) return result;
    }
  } catch {
    // A lost or unusable reply does not tell us whether the printer acted.
  }
  return { ...attempt, state: "not_confirmed" };
}

export const sendRecovery: Mutation<Send, RecoveryView> = {
  owner,
  record: ({ target }) => ["printer", target.id],
  write: submitRecovery,
  effects: (result, { target }, cache) => cache.replace(recoveryResource(target), result),
};

/** This explicit read can ask the printer for status; it never sends an action. */
export const checkRecovery: Mutation<RecoveryTarget, RecoveryView | null> = {
  owner,
  record: ({ id }) => ["printer", id],
  async write(target, context) {
    try {
      return await readRecovery(target, context, true);
    } catch {
      return null;
    }
  },
  effects: (result, target, cache) => {
    if (result) cache.replace(recoveryResource(target), result);
  },
};

function matchesAttempt(first: RecoveryAttempt, second: RecoveryAttempt) {
  return first.offer === second.offer && first.action === second.action && first.code === second.code;
}

/** Remember the submitted offer even if its POST is interrupted by a reload. */
export function rememberedAttempt(target: RecoveryTarget, offer: string, attempt?: RecoveryAttempt) {
  try {
    const key = `prism3d:recovery:${target.id}`;
    if (attempt) sessionStorage.setItem(key, JSON.stringify(attempt));
    const saved = sessionStorage.getItem(key);
    const value: unknown = saved && JSON.parse(saved);
    if (object(value) && value["offer"] === offer) {
      const { code, action } = value;
      if (typeof code === "string" && isPrintError(code) && isAction(action)) return { offer, code, action };
    }
  } catch {
    // Where session storage is blocked, the current visit still retains its attempt.
  }
  return undefined;
}

export function mergeRecovery(view: RecoveryView, read: RecoveryView, target: RecoveryTarget): RecoveryView {
  if (read.state === "ineligible") return read;
  if (read.state === "offered" && read.code === target.code) {
    // A report can still carry the offer just submitted. It is not an invitation to send again.
    if ("action" in view && read.offer === view.offer) return view;
    const attempt = rememberedAttempt(target, read.offer);
    return attempt ? { ...attempt, state: "not_confirmed" } : read;
  }
  if ("action" in read && ("action" in view ? matchesAttempt(view, read) : read.code === target.code)) return read;
  if (view.state === "pending") return { ...view, state: "not_confirmed" };
  return "action" in view ? view : unavailable;
}

export function canCheck(view: RecoveryView) {
  return view.state === "pending" || view.state === "not_confirmed" || view.state === "stale";
}
