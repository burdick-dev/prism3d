import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing, type TemplateResult } from "lit";
import type { Confirmation } from "../people/confirmation";
import { until } from "../people/roster";
import { SettingsReadError } from "../sign-in/session";
import type { Connection, Notice, Proxies, ProxyChange } from "./network-data";
import { addProxyForm, type ProxyRow, proxyActions, proxyListing, serveDetail } from "./proxy-view";

export type Asking = { readonly kind: "serve" } | { readonly kind: "remove"; readonly row: ProxyRow };
export interface Editor {
  mode: "closed" | "editing";
  busy: boolean;
  notice?: Notice | undefined;
  problem?: Notice | undefined;
}

export function questionView(
  asking: Asking,
  modal: {
    readonly confirm: Confirmation;
    readonly seen: string | null;
    readonly product: string;
    readonly busy: boolean;
    readonly notice: Notice | undefined;
    readonly visible: boolean;
    readonly close: () => void;
    readonly write: (input: ProxyChange) => void;
  },
) {
  const serve = asking.kind === "serve";
  return modal.confirm.view(
    "network",
    {
      title: serve ? "Trust Tailscale serve?" : `Stop trusting ${asking.row.name}?`,
      detail: serve
        ? serveDetail(modal.seen, modal.product)
        : `Requests through ${asking.row.network} are taken to come from it from now on. Devices behind it lose access to the Spoolman-compatible API unless they connect to ${modal.product} another way.`,
      action: serve ? "Trust" : "Stop trusting",
      waiting: serve ? "Trusting…" : "Removing…",
      busy: modal.busy,
      notice: modal.notice,
      cancel: modal.close,
      confirm: () => modal.write(serve ? asking : { kind: "remove", ids: asking.row.ids }),
    },
    modal.visible,
  );
}

export function failedWith(value: ReadValue<unknown> | undefined, status: number) {
  return value?.status === "failed" && value.error instanceof SettingsReadError && value.error.status === status;
}

function answer<T>(value: ReadValue<T> | undefined): T | undefined {
  return value?.status === "ready" || value?.status === "failed" ? value.data : undefined;
}

function alert(notice: Notice | undefined) {
  return notice ? html`<p class="banner" role="alert" data-code=${notice.code}>${notice.message}</p>` : nothing;
}

function readWarning(value: ReadValue<unknown> | undefined, data: unknown, message: string) {
  return value?.status === "failed"
    ? alert({
        code: "unread",
        message: data === undefined ? message : `${message} The settings below may be out of date.`,
      })
    : nothing;
}

function panel(title: string, copy: string, contents: TemplateResult, divider = false) {
  return html`<section aria-label=${title} class="settings-page-network-panel ${divider ? "settings-page-network-divider" : ""}">
    <h3 class="settings-page-network-title">${title}</h3><p class="settings-page-network-description">${copy}</p>
    ${contents}
  </section>`;
}

export function proxiesPanel(view: {
  readonly value: ReadValue<Proxies> | undefined;
  readonly editor: Editor;
  readonly asking: Asking | undefined;
  readonly copyNotice: string;
  readonly copy: (address: string) => void;
  readonly question: (event: Event, asking: Asking) => void;
  readonly edit: (open: boolean) => void;
  readonly add: (network: string, name: string) => void;
  readonly dialog: (asking: Asking, seen: string | null) => TemplateResult;
}) {
  const {
    value,
    editor: { busy, notice, problem, mode },
    asking,
    copyNotice,
    copy,
    question,
    edit,
    add,
    dialog,
  } = view;
  const data = answer(value);
  const detail =
    "When another proxy sits in front of this one, every request seems to come from it. Trust it here and requests to the Spoolman-compatible and filament APIs are followed back to the device that sent them.";
  const listing = data
    ? proxyListing({ data, busy, copyNotice, copy, remove: (event, row) => question(event, { kind: "remove", row }) })
    : nothing;
  const actions =
    data &&
    (mode === "editing"
      ? addProxyForm(busy, problem, () => edit(false), add)
      : proxyActions(
          data,
          busy,
          () => edit(true),
          (event) => question(event, { kind: "serve" }),
        ));
  return panel(
    "Trusted proxies",
    detail,
    html`
    ${readWarning(value, data, "Trusted proxies could not be read. Reload to try again.")}
    ${asking ? nothing : alert(notice)}
    ${listing}
    ${actions}
    ${asking ? dialog(asking, data?.seen_from ?? null) : nothing}`,
  );
}

export function tailscalePanel(view: {
  readonly value: ReadValue<Connection | null> | undefined;
  readonly guide: TemplateResult | typeof nothing;
  readonly product: string;
  readonly editor: Editor;
  readonly divider: boolean;
  readonly edit: (open: boolean) => void;
  readonly save: (secret: string, clientId: string) => void;
  readonly forget: () => void;
}) {
  const {
    value,
    product,
    editor: { busy, notice, problem, mode },
    divider,
    edit,
    save,
    forget,
  } = view;
  const data = answer(value);
  const detail = `Pick tailnet devices for the Spoolman allowlist by name. ${product} reads your tailnet's devices with a Tailscale API access token, or an OAuth client, that can read devices, and asks Tailscale's API only while one is saved.`;
  const form =
    mode === "editing"
      ? editTokenForm(product, busy, problem, () => edit(false), save)
      : html`<div class="actions settings-page-network-actions"><button type="button" ?disabled=${busy}
      @click=${() => edit(true)}>${data ? "Replace token" : "Add a token"}</button></div>`;
  return panel(
    "Tailscale",
    detail,
    html`
    ${readWarning(value, data, "Tailscale's settings could not be read. Reload to try again.")}
    ${alert(notice)}
    ${data?.read_failure ? alert({ code: "read_failure", message: data.read_failure }) : nothing}
    ${data !== undefined ? html`${tokenInfo(data, product, busy, forget)}${form}` : nothing}
    ${view.guide}`,
    divider,
  );
}

function tokenInfo(connection: Connection | null, product: string, busy: boolean, forget: () => void) {
  if (!connection)
    return html`<p class="hint">
    No token, so the allowlist takes addresses typed by hand. Putting ${product} itself on your tailnet needs no device-list token.
  </p>`;
  return html`<div class="settings-page-network-shown">
    <p>${product} reads your tailnet's devices with the token you saved. It isn't shown again.</p>
    <div class="settings-page-network-value">
      <div><p class="settings-page-network-value-label">Tailnet</p><code class="settings-page-network-code">${tailnetLine(connection)}</code></div>
      <button type="button" class="secondary" ?disabled=${busy} @click=${forget}>Remove token</button>
    </div>
  </div>`;
}

function editTokenForm(
  product: string,
  busy: boolean,
  problem: Notice | undefined,
  cancel: () => void,
  save: (secret: string, clientId: string) => void,
) {
  const submit = (event: Event) => {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    const data = new FormData(event.currentTarget);
    save(String(data.get("secret") ?? "").trim(), String(data.get("client") ?? "").trim());
  };
  return html`<form class="settings-page-network-form" @submit=${submit}>
    <div class="settings-page-network-fields">
      <label class="field">Access token or OAuth client secret
        <input type="password" name="secret" autocomplete="off" spellcheck="false">
      </label>
      <label class="field">OAuth client ID, only for an OAuth client
        <input name="client" autocomplete="off" spellcheck="false">
      </label>
      <p class="hint">Make one in Tailscale's admin console that can read devices and nothing else. For an OAuth client,
        give its ID too; for an access token, leave the ID empty. ${product} checks it with Tailscale before saving it,
        and never shows it again.</p>
    </div>
    ${alert(problem)}
    <div class="actions settings-page-network-actions">
      <button type="submit" ?disabled=${busy}>Save</button>
      <button type="button" class="secondary" ?disabled=${busy} @click=${cancel}>Cancel</button>
    </div>
  </form>`;
}

export function tailnetLine(connection: Connection, now: number = Date.now()): string {
  const devices = connection.devices === 1 ? "1 device" : `${connection.devices} devices`;
  const read = connection.read_at ? `read ${ago(connection.read_at, now)}` : "not read yet";
  return [connection.tailnet ?? "Your tailnet", devices, read].join(" · ");
}

function ago(time: string, now: number) {
  const minutes = Math.floor((now - Date.parse(time)) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes === 1) return "a minute ago";
  if (minutes < 60) return `${minutes} minutes ago`;
  return until(time);
}
