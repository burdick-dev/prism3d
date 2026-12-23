import { html, nothing } from "lit";
import { bambuControlCopy } from "../../fleet-data/bambu-control-copy";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import { printerHref } from "../../fleet-data/links";
import { machine } from "../../fleet-data/machine";
import { bambuControls, type Printer } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";

export type CardMenuView = {
  row: FleetPrinter;
  local: Printer | undefined;
  link: PrusaLink | undefined;
  admin: boolean;
  cloudAvailable: boolean;
  open: boolean;
  setOpen: (open: boolean, focus?: boolean) => void;
  editor: (mode: "edit" | "link", id: string) => void;
  remove: () => void;
  manage: (mode: "edit" | "remove") => void;
};

export function cardHeader(row: FleetPrinter, tools: ReturnType<typeof html>) {
  return html`<header class="printers-card-header">
    <div class="printers-card-well">${machine(row.model.drawing, 88, "machine printers-card-machine")}</div>
    <div class="printers-card-identity">
      <h2 class="printers-card-name" title=${row.name}>${row.name}</h2>
      <p class="model printers-card-model" title=${row.model.name}>${row.model.name}</p>
    </div>
    <div class="printers-card-tools">${tools}</div>
  </header>`;
}

type Items = { edit: { label: string; invoke: () => void } | undefined; connection: { label: string; invoke: () => void } | undefined; remove: { label: string; invoke: () => void } | undefined };

function items(view: CardMenuView): Items {
  const { row, local, link, admin, cloudAvailable, editor, remove, manage } = view;
  if ("snapshot" in row && !link && cloudAvailable) return {
    edit: { label: "Edit printer", invoke: () => manage("edit") },
    connection: row.snapshot.can_add_local === true ? { label: "Add local connection", invoke: () => editor("link", row.id) } : undefined,
    remove: { label: "Remove printer", invoke: () => manage("remove") },
  };
  return {
    edit: admin && local ? { label: link ? "Edit PrusaLink" : "Edit printer", invoke: () => editor("edit", local.id) } : undefined,
    connection: link && cloudAvailable
      ? { label: "Manage Prusa Connect", invoke: () => manage("edit") }
      : cloudAvailable && local?.model.protocol === "prusalink"
        ? { label: "Link Prusa Connect", invoke: () => editor("link", local.id) }
        : undefined,
    remove: admin && local ? { label: link ? "Remove PrusaLink" : "Remove printer", invoke: remove } : undefined,
  };
}

export function menu(host: HTMLElement, view: CardMenuView) {
  const { row, local, open, setOpen } = view;
  const { edit, connection, remove } = items(view);
  if (!edit && !connection) return nothing;
  const label = `Actions for ${row.name}`;
  function choose(invoke: () => void) {
    setOpen(false, true);
    invoke();
  }
  return html`<div class="card-menu printers-card-menu" @focusout=${(event: FocusEvent) => {
    const root = event.currentTarget;
    if (root instanceof HTMLElement && !(event.relatedTarget instanceof Node && root.contains(event.relatedTarget))) setOpen(false);
  }} @keydown=${(event: KeyboardEvent) => {
    if (event.key === "Escape" && open) {
      event.stopPropagation();
      setOpen(false, true);
    }
  }}>
    <button type="button" class="icon-button printers-card-menu-trigger" data-card-menu aria-label=${label}
      aria-expanded=${open} @click=${() => setOpen(!open)}>
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="3" cy="8" r="1.4" fill="currentColor"></circle>
        <circle cx="8" cy="8" r="1.4" fill="currentColor"></circle>
        <circle cx="13" cy="8" r="1.4" fill="currentColor"></circle>
      </svg>
    </button>
    ${open ? html`<ul class="printers-card-actions-list" aria-label=${label}>
      ${edit ? html`<li><button type="button" class="printers-card-menu-item" @click=${() => choose(edit.invoke)}>${edit.label}</button></li>` : nothing}
      ${view.admin && local ? html`<li><a class="printers-card-menu-item" href=${printerHref(host.ownerDocument, `/plate-check/${encodeURIComponent(local.id)}`)}>Plate check</a></li>` : nothing}
      ${connection ? html`<li><button type="button" class="printers-card-menu-item" @click=${() => choose(connection.invoke)}>${connection.label}</button></li>` : nothing}
      ${remove ? html`<li><button type="button" class="printers-card-menu-item danger-text" @click=${() => choose(remove.invoke)}>${remove.label}</button></li>` : nothing}
    </ul>` : nothing}
  </div>`;
}

export function accessMessage(printer: Printer, edit?: () => void) {
  const state = bambuControls(printer);
  const copy = state === "manual" ? bambuControlCopy.manual : state === "monitoring_only"
    ? (printer.developer_mode === "off" ? bambuControlCopy.off : bambuControlCopy.unverified)
    : undefined;
  if (!copy) return nothing;
  const message = html`<span><strong>${copy.title}</strong> · <span>${copy.detail}</span></span>`;
  return edit ? html`<button type="button" class="control-access printers-card-access" @click=${edit}>${message}<span aria-hidden="true">›</span></button>`
    : html`<p class="control-access printers-card-access">${message}</p>`;
}
