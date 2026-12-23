import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing, type TemplateResult } from "lit";
import type { Confirmation } from "../people/confirmation";
import { SettingsReadError } from "../sign-in/session";
import type { Notice, ProxyChange } from "./changes";
import { addProxyForm, type ProxyRow, proxyActions, proxyListing, serveDetail } from "./proxy-view";
import type { Connection, Proxies } from "./resources";
import { editTokenForm, tokenInfo } from "./token-view";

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
  return html`<section aria-label=${title} class=${divider ? "settings-page-network-divider" : ""}>
    <div class="section-head"><h3 class="settings-page-network-title">${title}</h3><p>${copy}</p></div>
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
    ${data !== undefined ? html`${tokenInfo(data, product, busy, forget)}${form}` : nothing}`,
    divider,
  );
}
