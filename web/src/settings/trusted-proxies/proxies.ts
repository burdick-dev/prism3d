import type { List } from "../address-list/requests";
import { day } from "../people/people";

/**
 * A proxy whose report of who it forwards for is believed (ADR 0025): the filament service follows a
 * request back through it to the address that sent it, for the Spoolman-compatible and public APIs.
 */
export type TrustedProxy = {
  id: string;
  /** One address bare, such as 192.168.1.5, or a range with its prefix, such as 10.0.0.0/30. */
  network: string;
  name: string;
  created_at: string;
  last_forwarded_at: string | null;
};

/** The trusted proxies, and the address the filament service saw this page's own request come from. */
export type Proxies = { proxies: TrustedProxy[]; seen_from: string | null };

export const unread = "Trusted proxies could not be read. Reload to try again.";
export const empty =
  "No trusted proxies. Each request is taken to come from the address that connected, which is right unless another proxy, such as Tailscale serve or a reverse proxy on your NAS, sits in front of this one.";
export const hint =
  "The address the proxy connects from, such as 192.168.1.5. Trust only proxies you run: a trusted proxy can say a request came from any address.";

export const proxies: List<Proxies> = {
  path: "/api/filament/trusted-proxies",
  unread,
  read: (body) => {
    const read = body as Partial<Proxies>;
    return read.proxies ? { proxies: read.proxies, seen_from: read.seen_from ?? null } : null;
  },
};

/** When a proxy was added, and when it last passed on a request. */
export function proxyLine(proxy: TrustedProxy): string {
  const used = proxy.last_forwarded_at
    ? `passed on a request ${day(proxy.last_forwarded_at)}`
    : "nothing passed on yet";
  return `Added ${day(proxy.created_at)} · ${used}`;
}
