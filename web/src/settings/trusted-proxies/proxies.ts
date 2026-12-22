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
export function proxyLine(proxy: Pick<TrustedProxy, "created_at" | "last_forwarded_at">): string {
  const used = proxy.last_forwarded_at
    ? `passed on a request ${day(proxy.last_forwarded_at)}`
    : "nothing passed on yet";
  return `Added ${day(proxy.created_at)} · ${used}`;
}

/** Where `tailscale serve` connects from in Prism3D's Tailscale container, which Trust Tailscale serve adds. */
export const tailscaleServe = ["127.0.0.1", "::1"];

/** Whether both of `tailscale serve`'s addresses are trusted already. */
export function servesTrusted(list: TrustedProxy[]): boolean {
  return tailscaleServe.every((address) => list.some((proxy) => proxy.network === address));
}

/** Proxies that share a name, such as Tailscale serve's two addresses, shown and removed as one. */
export type ProxyRow = Omit<TrustedProxy, "network"> & { network: string; ids: string[] };

const latest = (a: string | null, b: string | null) => (!a || (b && Date.parse(b) > Date.parse(a)) ? b : a);

/** The proxies as rows: one per name, in the order the first of each was added. */
export function proxyRows(list: TrustedProxy[]): ProxyRow[] {
  const rows = new Map<string, ProxyRow>();
  for (const proxy of list) {
    const row = rows.get(proxy.name);
    if (!row) {
      rows.set(proxy.name, { ...proxy, ids: [proxy.id] });
      continue;
    }
    row.ids.push(proxy.id);
    row.network = `${row.network}, ${proxy.network}`;
    row.last_forwarded_at = latest(row.last_forwarded_at, proxy.last_forwarded_at);
  }
  return [...rows.values()];
}

/** The address to trust instead of Tailscale serve's, when this request came from elsewhere; else null. */
export function trustInstead(seenFrom: string | null): string | null {
  return !seenFrom || tailscaleServe.includes(seenFrom) ? null : seenFrom;
}

/** What trusting Tailscale serve adds, and, when this request came from elsewhere, what to trust instead on the host. */
export function serveDetail(seenFrom: string | null, product = "Prism3D"): string {
  const adds = `Adds 127.0.0.1 and ::1, where tailscale serve connects from when it runs in ${product}'s Tailscale container.`;
  const instead = trustInstead(seenFrom);
  if (instead === null) return adds;
  return `${adds} With Tailscale on the host, trust ${instead} instead: the address this request came from.`;
}
