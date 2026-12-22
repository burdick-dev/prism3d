import { type Destination, PrusaError } from "./api";

export const stale = "The saved Prusa connection changed. Review your accounts and try again.";
const limited = "Prusa reached its request limit. Try again later.";
const messages = {
  cancelled: "Prusa sign-in was cancelled.",
  duplicate: "That Prusa account or connection name is already in use on your profile.",
  failed: "Could not finish Prusa sign-in. Try again.",
  limited,
  rejected: "Prusa rejected access. Check your account permissions and try again.",
  stale,
};
// The outcome in a return address is any text, so it is looked up as a plain record.
const byOutcome: Readonly<Record<string, string>> = messages;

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
  const [outcome, ...others] = params.getAll("prusa");
  const ids = params.getAll("prusa_id");
  if (outcome === undefined || others.length || params.has("community")) return {};
  if (outcome === "connected" && ids.length === 1 && isReturnPage(destination, params)) return { id: ids[0] };
  const error = Object.hasOwn(byOutcome, outcome) ? byOutcome[outcome] : undefined;
  if (error !== undefined) return { error };
  return {};
}

export function failure(error: unknown) {
  if (error instanceof PrusaError) {
    switch (error.code) {
      case "prusa_duplicate":
        return messages.duplicate;
      case "prusa_reconnect":
        return "Sign-in expired. Reconnect your Prusa account.";
      case "prusa_rejected":
        return messages.rejected;
    }
    const reasons: Record<number, string> = {
      403: "Open the workshop at its configured address before connecting to Prusa.",
      409: stale,
      422: "Choose a Prusa connection name of 1 to 60 characters.",
      429: limited,
      503: "Ask the workshop operator to check the Prusa setup and settings key.",
    };
    if (reasons[error.status]) return reasons[error.status];
  }
  return "Could not reach Prusa. Try again.";
}
