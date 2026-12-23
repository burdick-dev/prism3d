import { html, LitElement, nothing } from "lit";
import { amount } from "../add-spool/form";
import { fullness, grams, meters, thousands } from "../data/format";
import { type Weighing, weighSpool } from "../data/spool-changes";
import type { Spool } from "../data/spools";
import { publication } from "../publication";
import { taskProblem, valueFrom } from "./markup";
import { Task } from "./task";

/** A scale reading or remaining filament, never both. */
export function weighingOf(
  scale: string,
  left: string,
): { ok: true; weighing: Weighing } | { ok: false; error: string; code: string } {
  const reading = amount(scale, "g");
  const remaining = amount(left, "g");
  if (reading !== null && remaining !== null) {
    return { ok: false, error: "Give the scale reading or what is left, not both.", code: "both_weights" };
  }
  const value = reading ?? remaining;
  if (value === null) return { ok: false, error: "Enter a scale reading or what is left.", code: "no_weight" };
  if (!Number.isFinite(value) || value < 0) {
    return { ok: false, error: "Enter the weight in grams, such as 785.", code: "invalid_weight" };
  }
  return { ok: true, weighing: reading !== null ? { scale_grams: value } : { remaining_grams: value } };
}

export function scaleLabel(spool: Spool) {
  return spool.holder ? "Scale reading, with the spool" : "Scale reading, filament only";
}

function holderText(spool: Spool) {
  const holder = spool.holder;
  if (holder) return `${holder.kind === "own" ? "Its own spool" : holder.name} · ${grams(holder.empty_grams)} empty`;
  if (!spool.bought_as) return "Not known";
  return spool.bought_as === "refill" ? "None yet: bought as a refill" : "Its own spool · empty weight not known";
}

type Tile = { label: string; value: string; sub?: string };

function lengthTile(spool: Spool, narrow: boolean): Tile {
  const density = spool.filament?.density ?? null;
  const length = meters(spool.remaining_grams, density, spool.filament?.diameters[0] ?? 1.75);
  return {
    label: narrow ? "Length" : "Length left",
    value: length === null ? "—" : `${thousands(Math.round(length))} m`,
    sub: narrow ? "left" : density ? `${density} g/cm³` : "density not known",
  };
}

function tiles(spool: Spool, narrow: boolean): Tile[] {
  const holder = spool.holder;
  const empty: Tile = {
    label: "Empty spool",
    value: holder ? grams(holder.empty_grams) : "—",
    sub: holder
      ? holder.kind === "own"
        ? "its own spool"
        : holder.name
      : spool.bought_as === "refill"
        ? "no holder yet"
        : "not known",
  };
  const used = { label: "Used", value: grams(Math.max(0, spool.starting_grams - spool.remaining_grams)) };
  const full = { label: "Net when new", value: grams(spool.starting_grams) };
  return [...(narrow ? [] : [full]), empty, used, lengthTile(spool, narrow)];
}

class SpoolWeight extends LitElement {
  static override properties = {
    spool: { attribute: false },
    narrow: { attribute: false },
    editable: { attribute: false },
    scaleId: { attribute: false },
    onHolder: { attribute: false },
  };
  declare spool: Spool;
  declare narrow: boolean;
  declare editable: boolean;
  declare scaleId: string;
  declare onHolder: () => void;
  private scale = "";
  private left = "";
  private readonly task = new Task(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { spool, narrow } = this;
    const editable = this.editable && !spool.archived_at;
    const percent = `${fullness(spool.remaining_grams, spool.starting_grams) * 100}%`;
    return html`<section class="spool-panel filament-spool-detail-panel" aria-label="Weight">
      <header class="filament-spool-detail-panel-header"><h2 class="filament-spool-detail-panel-title">Weight</h2>
        ${narrow ? nothing : html`<p class="filament-spool-detail-note">Running low below 25%</p>`}</header>
      ${publication("filament-spool", (node) => {
        node.setAttribute("view", "weight");
        node.setAttribute("spool-code", spool.code);
      })}
      <span class="spool-meter filament-spool-detail-meter" aria-hidden="true">
        <span class="spool-level filament-spool-detail-level ${spool.running_low ? "low" : ""}"
        style=${`width:${percent}`}></span></span>
      <dl class="spool-tiles filament-spool-detail-tiles">${tiles(spool, narrow).map(
        (tile) => html`
        <div class="filament-spool-detail-tile"><dt class="filament-spool-detail-key">${tile.label}</dt>
          <dd class="filament-spool-detail-tile-value">${tile.value}</dd>
          ${tile.sub ? html`<dd class="sub filament-spool-detail-note">${tile.sub}</dd>` : nothing}</div>
      `,
      )}</dl>
      ${narrow ? nothing : this.holder(editable)}
      ${editable ? this.form() : nothing}
    </section>`;
  }

  private holder(editable: boolean) {
    const { spool } = this;
    return html`<div class="spool-holder filament-spool-detail-holder">
      <div class="filament-spool-detail-holder-text"><h3 class="filament-spool-detail-key">Holder</h3>
        <p class="spool-holder-value filament-spool-detail-strong">${holderText(spool)}</p>
        ${
          !spool.holder && spool.bought_as === "refill"
            ? html`<p class="spool-note filament-spool-detail-note">
          Weigh the filament on its own until it goes on a spool. Put it on a reusable spool before loading it into a printer.
        </p>`
            : nothing
        }
      </div>
      ${
        spool.holder && editable
          ? html`<button type="button" class="pill secondary filament-spool-detail-pill" @click=${this.onHolder}>
        Move to another spool</button>`
          : nothing
      }
    </div>`;
  }

  private form() {
    const { spool, narrow, task } = this;
    const known = spool.holder !== null || spool.bought_as === "refill";
    return html`<form class="spool-weigh filament-spool-detail-form" aria-label="Update weight" @submit=${this.save} novalidate>
      <div class="spool-weigh-fields filament-spool-detail-form-row">
        ${
          known
            ? html`<label class="filament-spool-detail-field"><span>${scaleLabel(spool)}</span>
          <input class="filament-spool-detail-input" id=${this.scaleId} inputmode="decimal" placeholder=${grams(spool.remaining_grams + (spool.holder?.empty_grams ?? 0))}
            @input=${(event: Event) => {
              this.scale = valueFrom(event);
            }}>
        </label>`
            : nothing
        }
        ${
          narrow && known
            ? nothing
            : html`<label class="filament-spool-detail-field"><span>${known ? "Or set what is left" : "What is left"}</span>
          <input class="filament-spool-detail-input" id=${known ? nothing : this.scaleId} inputmode="decimal" placeholder=${grams(spool.remaining_grams)}
            @input=${(event: Event) => {
              this.left = valueFrom(event);
            }}>
        </label>`
        }
        <button type="submit" class="pill secondary filament-spool-detail-pill" ?disabled=${task.busy}>${task.busy ? "Saving…" : "Save"}</button>
      </div>
      ${known ? nothing : html`<p class="spool-note filament-spool-detail-note">Add its empty spool weight in Edit to weigh it with a scale reading.</p>`}
      ${taskProblem(task)}
    </form>`;
  }

  private save(event: SubmitEvent) {
    event.preventDefault();
    const { spool } = this;
    const known = spool.holder !== null || spool.bought_as === "refill";
    const checked = weighingOf(known ? this.scale : "", known && this.narrow ? "" : this.left);
    if (!checked.ok) return this.task.fail(checked.error, checked.code);
    const form = event.currentTarget;
    void this.task.run(
      () => weighSpool(spool.code, checked.weighing),
      () => {
        this.scale = "";
        this.left = "";
        if (form instanceof HTMLFormElement) form.reset();
      },
    );
  }
}

customElements.define("filament-detail-weight", SpoolWeight);

export function weightCard(spool: Spool, narrow: boolean, editable: boolean, scaleId: string, onHolder: () => void) {
  return html`<filament-detail-weight .spool=${spool} .narrow=${narrow} .editable=${editable}
    .scaleId=${scaleId} .onHolder=${onHolder}></filament-detail-weight>`;
}
