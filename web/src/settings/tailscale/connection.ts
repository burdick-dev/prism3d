import { until } from "../people/people";

/** The Tailscale credential Settings keeps (ADR 0025), as the filament service shows it: never the secret. */
export type Connection = {
  kind: "access_token" | "oauth_client";
  saved_at: string;
  /** Such as example-tailnet.ts.net, once a read has found it. */
  tailnet: string | null;
  read_at: string | null;
  /** Why the last read failed, in Tailscale's words as the service puts them. */
  read_failure: string | null;
  devices: number;
};

export const path = "/api/filament/tailscale";

export const unread = "Tailscale's settings could not be read. Reload to try again.";
export function tokenCopy(product: string) {
  return {
    noToken: `No token, so the allowlist takes addresses typed by hand. Putting ${product} itself on your tailnet needs no token: see the Tailscale guide.`,
    savedLine: `${product} reads your tailnet's devices with the token you saved. It isn't shown again.`,
    hint: `Make one in Tailscale's admin console that can read devices and nothing else. For an OAuth client, give its ID too; for an access token, leave the ID empty. ${product} checks it with Tailscale before saving it, and never shows it again.`,
  };
}
export const { noToken, savedLine, hint } = tokenCopy("Prism3D");
export const askForCredential = "Paste an API access token, or an OAuth client's secret.";

/** The event the Tailscale section sends when the saved token or the devices read may have changed. */
export const changedEvent = "prism3d:tailscale";

/** Tells other sections, such as the Spoolman allowlist, to read the tailnet's devices again. */
export function announce(): void {
  window.dispatchEvent(new Event(changedEvent));
}

/** How long ago `time` was, as "just now", "4 minutes ago", or a date and time past an hour. */
export function ago(time: string, now: number = Date.now()): string {
  const minutes = Math.floor((now - Date.parse(time)) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes === 1) return "a minute ago";
  if (minutes < 60) return `${minutes} minutes ago`;
  return until(time);
}

/** The tailnet, how many devices are on it, and when it was read: "example-tailnet.ts.net · 7 devices · read 2 minutes ago". */
export function tailnetLine(connection: Connection, now: number = Date.now()): string {
  const devices = connection.devices === 1 ? "1 device" : `${connection.devices} devices`;
  const read = connection.read_at ? `read ${ago(connection.read_at, now)}` : "not read yet";
  return [connection.tailnet ?? "Your tailnet", devices, read].join(" · ");
}
