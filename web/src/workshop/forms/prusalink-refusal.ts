import { notices } from "../data/requests";

/** Why linking failed: `code` names it for a test, and `notice` is what a person reads. */
export type Problem = { code: string; notice: string };

const conflicts = new Map([
  [
    "prusa_cloud_identity_missing",
    "Prusa Connect couldn’t identify this printer. Refresh the printer in your fleet before trying again.",
  ],
  [
    "prusa_local_identity_missing",
    "PrusaLink couldn’t identify this printer. Check the address and the printer’s firmware.",
  ],
  ["prusa_identity_mismatch", "PrusaLink and Prusa Connect reported different printers. Check the local address."],
  ["prusalink_ambiguous", "Multiple workshop printers report the same hardware. Resolve the duplicate before linking."],
  ["prusalink_address_in_use", "This address is already in use. Check the workshop’s printer list."],
]);
const changed = "The Prusa connection may have changed. Close this dialog and refresh the printer list.";
const badKey =
  "Check the PrusaLink API key. If the printer does not support Digest authentication, use an HTTPS address.";
const offline = "Couldn’t reach PrusaLink. Check the address and make sure the printer is online.";

/** What to say for a refused link, from the answer's status and the server's code. */
export function refusal(status: number, code: unknown): Problem {
  if (status === 409) {
    const known = typeof code === "string" ? conflicts.get(code) : undefined;
    return known && typeof code === "string" ? { code, notice: known } : { code: "prusa_changed", notice: changed };
  }
  if (status === 502 && code === "prusalink_auth") return { code, notice: badKey };
  if (status === 502) return { code: "prusalink_unreachable", notice: offline };
  if (status === 401) return { code: "signed_out", notice: notices.signedOut };
  if (status === 403)
    return { code: "admin_required", notice: "You need workshop admin access to add a local printer." };
  if (status === 422) {
    return { code: "invalid", notice: "Go back and check the address, API key, model and shared details." };
  }
  return { code: "failed", notice: notices.failed };
}
