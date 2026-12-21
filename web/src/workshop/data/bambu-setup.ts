import { loginPath } from "../../sign-in/flow";
import type { DeveloperMode } from "./printers";
import { savedOutcome } from "./requests";

export type PrinterDraft = Record<string, string | boolean | number | null>;
type CheckOutcome = { mode: DeveloperMode; notice?: never } | { mode?: never; notice: string };

/** A check only reads the printer's status. It never saves the draft or sends a test command. */
export async function checkBambu(draft: PrinterDraft, signal: AbortSignal, id?: string): Promise<CheckOutcome> {
  const path = id ? `/api/printers/${id}/bambu-check` : "/api/printers/bambu-check";
  try {
    const response = await fetch(path, {
      method: "POST",
      credentials: "same-origin",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      // Camera addresses can contain credentials. Only the save request needs them.
      body: JSON.stringify(draft, ["model", "name", "location", "address", "serial", "token", "connection_revision"]),
      signal,
    });
    if (response.status === 401) window.location.assign(loginPath(window.location.pathname));
    const body = (await response.json().catch(() => null)) as { developer_mode?: unknown; error?: string } | null;
    const outcome = savedOutcome(response.status, body?.error);
    if (!outcome.ok) return { notice: outcome.notice };
    const mode = body?.developer_mode;
    if (mode === "on" || mode === "off" || mode === "unverified") return { mode };
    return { notice: "The printer check did not return a usable result. Check again before saving." };
  } catch {
    return { notice: "The connection was lost before the printer check finished. Try the check again." };
  }
}
