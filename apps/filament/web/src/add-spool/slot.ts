import { html, type LitElement, nothing } from "lit";
import { FROM_PRINTERS, navigate } from "../data/location";
import { type PlacementReview, stalePlacement } from "../data/placement-review";
import { type PrinterSlot, slotPath } from "../data/printer-slot";
import { catalogAddress } from "../data/remembered-search";
import { candidates, linkRfidTag, type RfidTag, type UntaggedSpool } from "../data/rfid-tags";
import { HOLDING } from "../data/spools";
import { link } from "../link";
import { listedCode } from "../listed-code";
import { spoolDialog } from "../spool-page/dialog";
import { banner } from "../ui";
import type { CatalogForm } from "./screens";

type Choice =
  | {
      kind: "ask";
      all: boolean;
      error: { message: string; code?: typeof stalePlacement | undefined } | null;
      busy: boolean;
    }
  | { kind: "new" };

export class SlotChoice {
  private state: Choice = { kind: "ask", all: false, error: null, busy: false };

  constructor(private readonly host: LitElement) {}

  reset() {
    this.state = { kind: "ask", all: false, error: null, busy: false };
  }

  asking(screen: CatalogForm) {
    const { state } = this;
    if (state.kind !== "ask") return false;
    // Refetching candidates may remove the last match, but cannot release a pending or stale review.
    if (state.busy || state.error?.code === stalePlacement) return true;
    const slot = screen.slot;
    return slot?.untagged != null && !slot.error && candidates(slot.untagged, screen.color.id, false).length > 0;
  }

  view(screen: CatalogForm, tag: RfidTag | null, current: () => boolean) {
    const { state } = this;
    const slot = screen.slot;
    if (state.kind !== "ask" || !slot?.untagged || !tag || !this.asking(screen)) return nothing;
    return whichSpool({
      colorId: screen.color.id,
      where: slot.where,
      placed: slot.placed,
      spools: slot.untagged,
      all: state.all,
      error: state.error,
      busy: state.busy,
      onAll: () => this.update({ ...state, all: true }),
      onPick: (spool) => void this.linkTag(spool.code, tag, screen.initial.placementReview, current),
      onNew: () => this.update({ kind: "new" }),
    });
  }

  private update(next: Choice) {
    this.state = next;
    this.host.requestUpdate();
  }

  private async linkTag(code: string, tag: RfidTag, proof: PlacementReview | null | undefined, current: () => boolean) {
    const { state } = this;
    if (state.kind !== "ask" || state.busy || state.error?.code === stalePlacement) return;
    const pending = { ...state, busy: true };
    this.update(pending);
    try {
      const linked = await linkRfidTag(code, tag, proof);
      if (!current()) return;
      if (linked.ok) navigate(`/filament/spools/${code}?${FROM_PRINTERS}`);
      else this.update({ ...pending, error: { message: linked.error, code: linked.code }, busy: false });
    } catch {
      if (current())
        this.update({ ...pending, error: { message: "The tag could not be linked. Try again." }, busy: false });
    }
  }
}

export function chosenColor(params: URLSearchParams): PrinterSlot["color"] {
  const filament = params.get("chosen_filament");
  const color = params.get("chosen_color");
  return filament && color ? { filament_id: filament, color_id: color } : null;
}

export function slotWhere(slot: PrinterSlot, params: URLSearchParams): string | null {
  if (!slot.place) return slotPath(params);
  return slot.place.position === null ? null : `Position ${slot.place.position}`;
}

export function unmatched(slot: PrinterSlot, params: URLSearchParams) {
  if (slot.spool) {
    const { code } = slot.spool;
    return html`<div class="empty">
      <h1 tabindex="-1">Already one of your spools</h1>
      <p>This slot's RFID tag is on spool ${code}.</p>
      ${link(`/filament/spools/${code}`, `Open spool ${code}`)}
    </div>`;
  }
  const described = [params.get("brand"), params.get("product")].filter(Boolean).join(" ") || "this filament";
  const reason = params.get("tag")
    ? `The catalog has no color of ${described} close to ${params.get("color") ?? "the slot's color"}.`
    : "This slot has no RFID tag, so it can't be added from the printer.";
  return html`<div class="empty">
    <h1 tabindex="-1">Color not found</h1>
    <p>${reason} Choose its color from the catalog to add it.</p>
    ${link(catalogAddress(), "Go to the catalog")}
  </div>`;
}

type Options = {
  colorId: string;
  where: string;
  placed: string | undefined;
  spools: UntaggedSpool[];
  all: boolean;
  busy: boolean;
  error: Extract<Choice, { kind: "ask" }>["error"];
  onAll: () => void;
  onPick: (spool: UntaggedSpool) => void;
  onNew: () => void;
};

function whichSpool(options: Options) {
  const { colorId, where, placed, spools, all, busy, error, onAll, onPick, onNew } = options;
  const blocked = busy || error?.code === stalePlacement;
  const cancel = () => window.location.assign("/");
  return spoolDialog({
    scope: "filament-add-spool",
    title: "Which of your spools is this?",
    detail: `${where} reads an unlinked RFID tag. Picking a spool links the tag and places it here.`,
    className: "rfid-dialog",
    onClose: cancel,
    body: html`
      ${placed ? html`<p>Picking a different spool moves ${placed} to Holding.</p>` : nothing}
      <ul class="filament-add-spool-rfid-choices">
        ${candidates(spools, colorId, all).map((spool) => spoolOption(spool, blocked, onPick))}
        ${
          all
            ? nothing
            : html`<li class="filament-add-spool-rfid-choice"><button type="button" class="filament-add-spool-rfid-more" ?disabled=${busy} @click=${onAll}>
          <strong>Show all untagged spools</strong><small class="filament-add-spool-rfid-note">When the slot's color was matched wrongly</small>
        </button></li>`
        }
      </ul>
      <p class="filament-add-spool-rfid-note">Only spools without an RFID tag are listed, the slot's catalog color first.</p>
      ${error ? banner(error.message, error.code ?? "rfid-link-refused") : nothing}
      <div class="filament-add-spool-actions">
        <button type="button" class="pill secondary filament-inventory-pill" @click=${cancel}>Cancel</button>
        <button type="button" class="pill primary filament-inventory-pill" ?disabled=${blocked} @click=${onNew}>Add as a new spool</button>
      </div>`,
  });
}

function spoolOption(spool: UntaggedSpool, busy: boolean, onPick: Options["onPick"]) {
  return html`<li class="filament-add-spool-rfid-choice">
    <span class="filament-add-spool-rfid-main">
      <strong>${spool.name ?? "Unknown color"}${listedCode(spool.code)}</strong>
      <small class="filament-add-spool-rfid-note">${spool.place ?? HOLDING} · about ${Math.round(spool.remaining_grams)} g left</small>
    </span>
    <button type="button" class="filament-add-spool-text-link" ?disabled=${busy} aria-label=${`This one, spool ${spool.code}`}
      @click=${() => onPick(spool)}>This one</button>
  </li>`;
}
