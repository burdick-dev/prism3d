import { type Accounts, type Job, PrusaError } from "./prusa-api";

export type Problem = { code: string; message: string };
const messages = {
  cancelled: "Prusa sign-in was cancelled.",
  duplicate: "That Prusa account or connection name is already in use on your profile.",
  failed: "Could not finish Prusa sign-in. Try again.",
  limited: "Prusa reached its request limit. Try again later.",
  rejected: "Prusa rejected access. Check your account permissions and try again.",
  stale: "The saved Prusa connection changed. Review your accounts and try again.",
};
const problem = (code: keyof typeof messages): Problem => ({ code, message: messages[code] });
export const stale = problem("stale");
const byOutcome = new Map(Object.entries(messages));
const returnAnchors = new Map([
  ["general", "#connected-accounts"],
  ["projects", "#community-accounts"],
]);

function returnedId(params: URLSearchParams, hash: string) {
  const [id, ...otherIds] = params.getAll("prusa_id");
  const [category, ...otherCategories] = params.getAll("category");
  if (otherIds.length || otherCategories.length || !category) return undefined;
  return returnAnchors.get(category) === hash ? id : undefined;
}

/** Read the captured return before history scrub. A return is a hint, not admission evidence. */
export function prusaReturn({ searchParams: params, hash }: URL) {
  const [outcome, ...other] = params.getAll("prusa");
  if (!outcome || other.length || params.has("community")) return {};
  if (outcome === "connected") {
    const id = returnedId(params, hash);
    return id === undefined ? {} : { id };
  }
  const message = byOutcome.get(outcome);
  return message === undefined ? {} : { error: { code: outcome, message } };
}

export function advertisedConnection(accounts: Accounts | undefined, id: string | undefined, revision?: string) {
  if (!accounts?.enabled || !id) return undefined;
  return accounts.connections.find(
    (account) =>
      account.id === id && account.status === "connected" && (revision === undefined || account.revision === revision),
  );
}

export function selectionFailure(job: Job, error: unknown): Problem | undefined {
  if (
    (job.action === "test-printers" || job.action === "enroll") &&
    error instanceof PrusaError &&
    error.status === 422
  )
    return { code: "selection", message: "Check your printer selection, names and locations." };
  return undefined;
}

export function failure(error: unknown): Problem {
  if (error instanceof PrusaError) {
    switch (error.code) {
      case "prusa_duplicate":
        return problem("duplicate");
      case "prusa_reconnect":
        return { code: "reconnect", message: "Sign-in expired. Reconnect your Prusa account." };
      case "prusa_rejected":
        return problem("rejected");
    }
    const reasons: Record<number, Problem> = {
      403: { code: "address", message: "Open the workshop at its configured address before connecting to Prusa." },
      409: stale,
      422: { code: "name", message: "Choose a Prusa connection name of 1 to 60 characters." },
      429: problem("limited"),
      503: { code: "setup", message: "Ask the workshop operator to check the Prusa setup and settings key." },
    };
    const reason = reasons[error.status];
    if (reason) return reason;
  }
  return { code: "unreachable", message: "Could not reach Prusa. Try again." };
}
