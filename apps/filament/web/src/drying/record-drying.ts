import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import { live } from "lit/directives/live.js";
import { repeat } from "lit/directives/repeat.js";
import { type DryingSpool, localInput, pickedDetail, suggestion, suggestionTitle, suggestionWhy } from "../data/drying";
import type { Places } from "../data/places";
import { readValue } from "../data/query";
import { listedText } from "../data/spool-names";
import type { Shelf } from "../data/spools";
import { capabilities } from "../host";
import { listedCode } from "../listed-code";
import { swatch } from "../swatch";
import { banner } from "../ui";
import { dryingDialog } from "./dialog";
import { DryingEditor } from "./editor";
import { placesResource, recordMutation, shelfResource } from "./stock";
import { dryingClass, dryingControl } from "./styles";
import { inputValue, readTiming, timingFields } from "./timing";

/** Without both lists, only Somewhere else and the initial spools can be picked. */
const UNREAD = "Your dryers and spools could not be read, so only Somewhere else is listed. Close and try again.";
const ELSEWHERE = "";

class RecordDrying extends DryingEditor {
  static override properties = { dryer: { type: String }, spools: { attribute: false } };

  declare dryer: string | null;
  declare spools: readonly DryingSpool[];
  private readonly places = new ResourceController<Places>(this);
  private readonly shelf = new ResourceController<Shelf>(this);
  private where: string | null = null;
  private picked: readonly DryingSpool[] = [];
  private picking = false;
  private temperature: string | null = null;
  private hours: string | null = null;
  private opened = "";
  private started: string | null = null;
  private notes = "";
  private error: string | null = null;

  protected override willUpdate(changed: PropertyValues<this>) {
    super.willUpdate(changed);
    if (this.opened) return;
    this.places.use(this.runtime, placesResource);
    this.shelf.use(this.runtime, shelfResource);
    this.where = this.dryer ?? null;
    this.picked = this.spools ?? [];
    // Keep this instant even if clocks turn back while the dialog is open.
    this.opened = new Date().toISOString();
  }

  private choices() {
    const { value: places, error: placesError } = readValue(this.places.value);
    const { value: shelf, error: shelfError } = readValue(this.shelf.value);
    const unread = Boolean(placesError || shelfError);
    const pending = !unread && (!places || !shelf);
    const dryers = unread ? [] : (places?.places.filter((place) => place.kind === "dryer") ?? []);
    const available = unread
      ? []
      : (shelf?.groups.flatMap((group) =>
          group.spools.map(({ code, color }) => ({
            code,
            color,
            filament: group.filament,
          })),
        ) ?? []);
    const chosen = this.where ?? dryers[0]?.code ?? ELSEWHERE;
    const place = dryers.some(({ code }) => code === chosen) ? chosen : ELSEWHERE;
    return {
      unread,
      pending,
      dryers,
      place,
      addable: available.filter(({ code }) => !this.picked.some((spool) => spool.code === code)),
    };
  }

  private get settings() {
    const suggested = suggestion([...this.picked]);
    return {
      suggested,
      temperature: this.temperature ?? (suggested?.temperature == null ? "" : String(suggested.temperature)),
      hours: this.hours ?? (suggested?.hours == null ? "" : String(suggested.hours)),
    };
  }

  private submit(event: SubmitEvent) {
    event.preventDefault();
    const { pending, place } = this.choices();
    if (pending || this.change.busy) return;
    const { temperature, hours } = this.settings;
    const timing = readTiming(temperature, hours, this.started ?? this.opened);
    this.error = !this.picked.length ? "Pick a spool." : timing.ok ? null : timing.error;
    this.requestUpdate();
    if (this.error || !timing.ok) return;
    void this.change.run(
      this.runtime,
      recordMutation,
      {
        ...timing.value,
        place: place || null,
        spools: this.picked.map(({ code }) => code),
        notes: this.notes.trim() || null,
      },
      this.close,
    );
  }

  private selectPlace({ dryers, place }: ReturnType<RecordDrying["choices"]>) {
    return html`<label class=${dryingControl("field")}><span>Where</span>
      <select class=${dryingControl("input")} .value=${live(place)} @change=${(event: Event) => {
        this.where = inputValue(event);
        this.requestUpdate();
      }}>
        ${dryers.map((dryer) => html`<option value=${dryer.code} ?selected=${place === dryer.code}>${dryer.name}</option>`)}
        <option value="" ?selected=${place === ""}>Somewhere else</option>
      </select>
    </label>`;
  }

  private pick(addable: readonly DryingSpool[]) {
    if (!this.picking)
      return html`<button type="button" class=${dryingClass("pick", "drying-pick")}
      @click=${() => {
        this.picking = true;
        this.requestUpdate();
      }}>+ Pick a spool</button>`;
    return html`<label class=${dryingControl("field")}><span>Pick a spool</span>
      <select class=${dryingControl("input")} @change=${(event: Event) => {
        const chosen = addable.find(({ code }) => code === inputValue(event));
        if (chosen) this.picked = [...this.picked, chosen];
        this.picking = false;
        this.requestUpdate();
      }}>
        <option value="">Choose one</option>
        ${addable.map((spool) => html`<option value=${spool.code}>${listedText(spool.color?.name, spool.code)} · ${pickedDetail(spool)}</option>`)}
      </select>
    </label>`;
  }

  private spoolsField(addable: readonly DryingSpool[]) {
    return html`<fieldset class=${dryingClass("spools", "drying-spools")}>
      <legend class=${dryingClass("legend")}>Spools</legend>
      <ul class=${dryingClass("picked-list")}>${repeat(
        this.picked,
        (spool) => spool.code,
        (spool) => html`<li class=${dryingClass("picked-row")}>
        <span class=${dryingClass("picked-chip", "place-chip")}>
          ${swatch({ hex: spool.color?.hex ?? null, hexes: spool.color?.hexes })}
          <span class=${dryingClass("chip-label")}><strong>${spool.color?.name ?? "Unknown color"}${listedCode(spool.code)}</strong>
          <small class=${dryingClass("chip-detail")}>${pickedDetail(spool)}</small>
        </span></span>
        <button type="button" class=${dryingClass("remove", dryingControl("text-link"))} aria-label=${`Remove spool ${spool.code}`}
          @click=${() => {
            this.picked = this.picked.filter((other) => other.code !== spool.code);
            this.requestUpdate();
          }}>Remove</button>
      </li>`,
      )}</ul>
      ${this.pick(addable)}
    </fieldset>`;
  }

  private timing() {
    const { temperature, hours, suggested } = this.settings;
    return html`${timingFields({
      temperature,
      hours,
      started: this.started ?? localInput(this.opened),
      setTemperature: (value) => {
        this.temperature = value;
        this.requestUpdate();
      },
      setHours: (value) => {
        this.hours = value;
        this.requestUpdate();
      },
      setStarted: (value) => {
        this.started = value;
        this.requestUpdate();
      },
    })}
    ${
      suggested
        ? html`<div class=${dryingClass("suggestion", "drying-suggestion")}>
      <p class=${dryingClass("suggestion-title")}>${suggestionTitle(suggested)}</p><small class=${dryingClass("suggestion-note")}>${suggestionWhy(suggested)}</small>
    </div>`
        : nothing
    }`;
  }

  protected override render() {
    const choices = this.choices();
    return dryingDialog(this, {
      title: "Record drying",
      detail: "One drying run for every spool in it. Each spool’s last dried date is set when you save.",
      className: dryingClass("record", "record-drying"),
      onClose: this.close,
      body: html`<form class=${dryingControl("form", "spool-form")} @submit=${(event: SubmitEvent) => this.submit(event)} novalidate>
        ${choices.unread ? banner(UNREAD, "unread_stock") : nothing}
        ${this.selectPlace(choices)}
        ${this.spoolsField(choices.addable)}
        ${this.timing()}
        <label class=${dryingControl("field")}><span>Notes</span><input class=${dryingControl("input")} placeholder="Optional" .value=${live(this.notes)}
          @input=${(event: Event) => {
            this.notes = inputValue(event);
          }}></label>
        <p class=${dryingControl("note", "spool-note")}>Recording drying doesn’t move the spools.${capabilities(this.ownerDocument).printers ? " An AMS that dries records its own runs." : ""}</p>
        ${this.error ? banner(this.error, "invalid_run") : this.change.notice()}
        <div class=${dryingControl("actions", "spool-actions")}>
          <button type="button" class=${dryingControl("pill", "pill secondary")} ?disabled=${this.change.busy} @click=${this.close}>Cancel</button>
          <button type="submit" class=${dryingControl("pill", "pill primary")} ?disabled=${this.change.busy || choices.pending}>
            ${this.change.busy ? "Saving…" : "Save drying"}
          </button>
        </div>
      </form>`,
    });
  }
}

if (!customElements.get("filament-record-drying")) customElements.define("filament-record-drying", RecordDrying);

declare global {
  interface HTMLElementTagNameMap {
    "filament-record-drying": RecordDrying;
  }
}
