import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { styleMap } from "lit/directives/style-map.js";
import { filamentTitle, slotPlace } from "../../fleet-data/filament";
import { materialName } from "../../fleet-data/material";
import type { Slot } from "../../fleet-data/printers";
import { assignmentFailed, assignSpool } from "./assign-resource";
import { type Candidate, candidatesOf, candidatesResource, matches, type Stock, searched } from "./candidates";
import type { SlotPlace } from "./slot-inventory";
import type { Tile } from "./slots";

type Draft = {
  tile: Tile;
  place: SlotPlace;
  runtime: BrowserRuntime;
  session: BrowserRuntime["session"];
  query: string;
  only: boolean;
  code: string;
  busy: boolean;
  stale: boolean;
  refusal: string | null;
};

/** The modal outlives the popover. Writes may finish after Cancel, but only the current draft closes. */
export class AssignmentDialog implements ReactiveController {
  private draft: Draft | undefined;
  private readonly candidates: ResourceController<Stock[]>;

  constructor(
    private readonly host: ReactiveControllerHost & HTMLElement,
    private readonly restoreFocus: (id: string) => void,
  ) {
    this.candidates = new ResourceController(host);
    host.addController(this);
  }

  get tileId() {
    return this.draft?.tile.id;
  }

  open(tile: Tile, place: SlotPlace, runtime: BrowserRuntime) {
    this.draft = {
      tile,
      place,
      runtime,
      session: runtime.session,
      query: "",
      only: true,
      code: "",
      busy: false,
      stale: false,
      refusal: null,
    };
    this.candidates.use(runtime, candidatesResource);
    this.host.requestUpdate();
  }

  checkAccess(runtime: BrowserRuntime | undefined) {
    if (this.draft && (runtime !== this.draft.runtime || runtime.session !== this.draft.session)) this.close(false);
  }

  hostUpdated() {
    const modal = this.modal();
    if (this.draft && modal && !modal.open) {
      modal.showModal();
      modal.querySelector("input")?.focus();
    }
  }

  hostDisconnected() {
    this.close(false);
  }

  private modal() {
    return this.host.querySelector<HTMLDialogElement>("dialog.printers-filament-assign");
  }

  private close(restore = true) {
    const draft = this.draft;
    if (!draft) return;
    this.draft = undefined;
    const modal = this.modal();
    if (modal?.open) modal.close();
    this.candidates.use(undefined, undefined);
    if (restore) this.restoreFocus(draft.tile.id);
    this.host.requestUpdate();
  }

  private async assign(draft: Draft, chosen: Candidate) {
    if (this.draft !== draft || blocked(draft) || draft.session !== draft.runtime.session) return;
    draft.busy = true;
    draft.refusal = null;
    this.host.requestUpdate();
    try {
      const outcome = await draft.runtime.mutate(assignSpool, { code: chosen.code, place: draft.place });
      if (this.draft !== draft) return;
      if (outcome.status === "assigned") this.close();
      else {
        draft.refusal = outcome.reason;
        draft.stale = outcome.status === "stale";
      }
    } catch {
      if (this.draft === draft) draft.refusal = assignmentFailed;
    } finally {
      if (this.draft === draft) {
        draft.busy = false;
        this.host.requestUpdate();
      }
    }
  }

  render(title: string) {
    const draft = this.draft;
    if (!draft) return nothing;
    const { slot, unit } = draft.tile;
    const result = this.candidates.value;
    const shown =
      result?.status === "ready"
        ? candidatesOf(result.data, slot).filter(
            (spool) => (!draft.only || matches(spool)) && searched(draft.query, spool),
          )
        : [];
    const chosen = shown.find((spool) => spool.code === draft.code);
    const unavailable = result && result.status !== "ready" && result.status !== "loading";
    return html`
      <dialog class="printers-filament-assign" aria-labelledby=${title}
        @cancel=${(event: Event) => {
          event.preventDefault();
          this.close();
        }}
        @mousedown=${(event: Event) => {
          if (event.target === event.currentTarget) this.close();
        }}>
        <div class="printers-filament-assign-body">
          <h2 class="printers-filament-assign-title" id=${title}>Assign a spool to ${slotPlace(slot, unit.name)}</h2>
          ${reported(slot)}
          <input type="search" aria-label="Search your spools" placeholder="Search by name, color or code"
            .value=${draft.query}
            @input=${(event: Event) => {
              if (event.target instanceof HTMLInputElement) this.change({ query: event.target.value });
            }}>
          <label class="printers-filament-only">
            <input type="checkbox" .checked=${draft.only}
              @change=${(event: Event) => {
                if (event.target instanceof HTMLInputElement) this.change({ only: event.target.checked });
              }}>
            Only ${reportedWords(slot)}
          </label>
          ${this.spools(draft, shown, result?.status === "ready", unavailable === true)}
          ${draft.refusal ? html`<p role="alert">${draft.refusal}</p>` : nothing}
          <div class="printers-filament-assign-actions">
            <button class="printers-filament-assign-button secondary" type="button" @click=${() => this.close()}>Cancel</button>
            <button class="printers-filament-assign-button" type="button" ?disabled=${!chosen || blocked(draft)}
              @click=${() => {
                if (chosen) void this.assign(draft, chosen);
              }}>${draft.busy ? "Assigning…" : "Assign"}</button>
          </div>
        </div>
      </dialog>`;
  }

  private change(change: Partial<Pick<Draft, "query" | "only" | "code">>) {
    if (!this.draft) return;
    Object.assign(this.draft, change);
    this.host.requestUpdate();
  }

  private spools(draft: Draft, shown: readonly Candidate[], ready: boolean, unavailable: boolean) {
    if (unavailable) {
      return html`<p class="printers-filament-assign-note" role="alert">Your spools can't be read right now.
        <button type="button" class="printers-filament-link" @click=${() => this.candidates.retry()}>Try again</button>
      </p>`;
    }
    if (!ready) return html`<p class="printers-filament-assign-note" role="status">Looking for your spools…</p>`;
    if (!shown.length) {
      return html`<p class="printers-filament-assign-note">
        ${draft.only ? "None of your spools match. Switch off the filter above to see them all." : "None of your spools fit."}
      </p>`;
    }
    return html`<fieldset class="printers-filament-assign-list">
      <legend class="printers-filament-sr">Your spools</legend>
      ${repeat(
        shown,
        (spool) => spool.code,
        (spool) => html`
        <label class="printers-filament-assign-row">
          <input type="radio" name="spool" .value=${spool.code} .checked=${draft.code === spool.code}
            @change=${() => this.change({ code: spool.code })}>
          <i class="printers-filament-assign-swatch" style=${styleMap({ backgroundColor: spool.hex ?? "transparent" })} aria-hidden="true"></i>
          <span class="printers-filament-candidate"><strong>${spool.name}</strong>
            <small class="printers-filament-candidate-reading">${spool.code} · ${spool.grams} g</small></span>
        </label>`,
      )}
    </fieldset>`;
  }
}

function blocked({ busy, stale }: Draft) {
  return busy || stale;
}

function reportedWords(slot: Slot) {
  const material = slot.material ? materialName(slot.material) : null;
  if (material && slot.color) return `${material} in a close color`;
  return material ?? (slot.color ? "a close color" : "this slot");
}

function reported(slot: Slot) {
  if (slot.unreported) {
    return html`<p class="printers-filament-assign-reported">${slot.loaded ? "From your inventory: " : ""}${filamentTitle(slot)}.</p>`;
  }
  const text =
    [slot.material ? materialName(slot.material) : null, slot.color].filter(Boolean).join(" · ") || "no filament";
  return html`<p class="printers-filament-assign-reported">
    ${slot.color ? html`<i class="printers-filament-assign-swatch" style=${styleMap({ backgroundColor: slot.color })} aria-hidden="true"></i>` : nothing}
    The slot reports ${text}.
  </p>`;
}
