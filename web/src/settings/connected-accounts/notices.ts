import { type Destination, PrusaError } from "./api";

/** What went wrong: `code` names it for a test, and the message is what a person reads. */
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
// The outcome in a return address is any text, so only the listed outcomes are looked up.
const byOutcome = new Map(Object.entries(messages));

/** The value when there is exactly one. */
function only(values: string[]) {
  const [value, ...others] = values;
  return others.length ? undefined : value;
}

function isReturnPage(destination: Destination, params: URLSearchParams) {
  const categories = params.getAll("category");
  if (destination === "printers") return window.location.pathname === "/" && categories.length === 0;
  if (categories.length !== 1) return false;
  const { hash } = window.location;
  if (categories[0] === "general") return hash === "#connected-accounts";
  return categories[0] === "projects" && hash === "#community-accounts";
}

// The return is a hint about which account to check, never evidence of success.
export function signInReturn(destination: Destination) {
  const params = new URLSearchParams(window.location.search);
  const outcome = only(params.getAll("prusa"));
  const ids = params.getAll("prusa_id");
  if (outcome === undefined || params.has("community")) return {};
  if (outcome === "connected" && ids.length === 1 && isReturnPage(destination, params)) return { id: ids[0] };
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
