import { PrusaError } from "./prusa-api";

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

/** Read the captured return before history scrub. A return is a hint, not admission evidence. */
export function prusaReturn({ searchParams: params, hash }: URL) {
  const [outcome, ...other] = params.getAll("prusa");
  if (!outcome || other.length || params.has("community")) return {};
  const ids = params.getAll("prusa_id");
  const [category, ...categories] = params.getAll("category");
  const target =
    (category === "general" && hash === "#connected-accounts") ||
    (category === "projects" && hash === "#community-accounts");
  if (outcome === "connected" && ids.length === 1 && !categories.length && target) return { id: ids[0] };
  const message = byOutcome.get(outcome);
  return message === undefined ? {} : { error: { code: outcome, message } };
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
