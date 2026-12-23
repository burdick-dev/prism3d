import { html, nothing } from "lit";
import { day } from "../people/roster";
import type { Notice } from "./changes";
import type { Proxies } from "./resources";

const loopbacks = ["127.0.0.1", "::1"];
const empty =
  "No trusted proxies. Each request is taken to come from the address that connected, which is right unless another proxy, such as Tailscale serve or a reverse proxy on your NAS, sits in front of this one.";
const hint =
  "The address the proxy connects from, such as 192.168.1.5. Trust only proxies you run: a trusted proxy can say a request came from any address.";

export interface ProxyRow {
  readonly name: string;
  readonly network: string;
  readonly created: string;
  readonly used: string | null;
  readonly ids: readonly string[];
}

export function proxyRows({ proxies }: Proxies): ProxyRow[] {
  const rows = new Map<string, ProxyRow>();
  for (const { id, name, network, created_at, last_forwarded_at } of proxies) {
    const row = rows.get(name);
    const used =
      !row?.used || (last_forwarded_at && Date.parse(last_forwarded_at) > Date.parse(row.used))
        ? last_forwarded_at
        : row.used;
    rows.set(
      name,
      row
        ? { ...row, ids: [...row.ids, id], network: `${row.network}, ${network}`, used }
        : { name, ids: [id], network, created: created_at, used },
    );
  }
  return [...rows.values()];
}

export function serveDetail(seenFrom: string | null, product: string) {
  const base = `Adds 127.0.0.1 and ::1, where tailscale serve connects from when it runs in ${product}'s Tailscale container.`;
  return !seenFrom || loopbacks.includes(seenFrom)
    ? base
    : `${base} With Tailscale on the host, trust ${seenFrom} instead: the address this request came from.`;
}

interface Listing {
  readonly data: Proxies;
  readonly busy: boolean;
  readonly copyNotice: string;
  readonly copy: (address: string) => void;
  readonly remove: (event: Event, row: ProxyRow) => void;
}

export function proxyListing({ data, busy, copyNotice, copy, remove }: Listing) {
  const seen = data.seen_from;
  return html`
    ${
      seen
        ? html`<div class="settings-page-network-shown">
      <p>This request came from ${seen}. If that is a proxy rather than your computer, it is the address to trust.</p>
      <div class="settings-page-network-value">
        <div><p class="settings-page-network-value-label">Address seen</p><code class="settings-page-network-code">${seen}</code></div>
        <button type="button" class="secondary" aria-label="Copy address seen" @click=${() => copy(seen)}>Copy</button>
      </div>
      <p class="hint" aria-live="polite">${copyNotice}</p>
    </div>`
        : nothing
    }
    ${
      data.proxies.length
        ? html`<div class="providers">${proxyRows(data).map(
            (row) =>
              html`<article class="provider" aria-label=${row.name}>
        <div><p class="provider-name">${row.name}</p><p class="settings-page-network-address">${row.network}</p>
          <p>Added ${day(row.created)} · ${row.used ? `passed on a request ${day(row.used)}` : "nothing passed on yet"}</p></div>
        <button type="button" class="secondary" aria-label="Remove ${row.name}" ?disabled=${busy}
          @click=${(event: Event) => remove(event, row)}>Remove</button>
      </article>`,
          )}</div>`
        : html`<p class="hint">${empty}</p>`
    }`;
}

export function proxyActions(data: Proxies, busy: boolean, add: () => void, serve: (event: Event) => void) {
  const trusted = loopbacks.every((network) => data.proxies.some((proxy) => proxy.network === network));
  return html`<div class="actions settings-page-network-actions">
    <button type="button" ?disabled=${busy} @click=${add}>Add a proxy</button>
    ${trusted ? nothing : html`<button type="button" class="secondary" ?disabled=${busy} @click=${serve}>Trust Tailscale serve</button>`}
  </div>`;
}

export function addProxyForm(
  busy: boolean,
  problem: Notice | undefined,
  cancel: () => void,
  add: (network: string, name: string) => void,
) {
  const submit = (event: Event) => {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    const data = new FormData(event.currentTarget);
    add(String(data.get("network") ?? "").trim(), String(data.get("name") ?? "").trim());
  };
  return html`<form class="settings-page-network-form" @submit=${submit}>
    <div class="settings-page-network-fields">
      <label class="field">Address <input name="network" autocomplete="off" spellcheck="false"></label>
      <label class="field">What it is <input name="name" maxlength="80"></label>
      <p class="hint">${hint}</p>
    </div>
    ${problem ? html`<p class="banner" role="alert" data-code=${problem.code}>${problem.message}</p>` : nothing}
    <div class="actions settings-page-network-actions">
      <button type="submit" ?disabled=${busy}>Add</button>
      <button type="button" class="secondary" ?disabled=${busy} @click=${cancel}>Cancel</button>
    </div>
  </form>`;
}
