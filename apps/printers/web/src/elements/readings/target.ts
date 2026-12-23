import { html, LitElement, nothing, type PropertyValues } from "lit";
import { live } from "lit/directives/live.js";
import { styleMap } from "lit/directives/style-map.js";
import { actionLabel } from "../../fleet-data/panel-text";
import type { Choices } from "../../fleet-data/presets";
import { noticeName, notices } from "../../fleet-data/requests";
import { ReadingCommand, type RunCommand } from "./command";
import { changed, type Setter, type Unit } from "./models";

const step = 5;

function judge(entered: string, choices: Choices) {
  const value = entered.trim() === "" ? Number.NaN : Number(entered);
  const valid = Number.isFinite(value);
  const whole = valid ? Math.round(value) : 0;
  const low = valid && whole !== 0 && whole < choices.floor;
  // Off for a faulty heater is worth sending even if the previous target was unknown.
  const different = valid && (whole !== choices.start || whole === choices.opens);
  return { valid, whole, low, ready: different && !low && whole >= 0 };
}

function stepFrom(whole: number, by: number, choices: Choices) {
  const next = Math.min(choices.limit, Math.max(0, whole + by));
  if (next === 0 || next >= choices.floor) return next;
  return by > 0 ? Math.min(choices.limit, Math.ceil(choices.floor / step) * step) : 0;
}

class ReadingTarget extends LitElement {
  static override properties = {
    options: { attribute: false, hasChanged: changed },
    value: { attribute: false },
    unit: { attribute: false },
    run: { attribute: false },
    expanded: { attribute: false },
    draft: { state: true },
  };

  declare options: Setter;
  declare value: number;
  declare unit: Unit;
  declare run: RunCommand;
  declare expanded: boolean;
  declare private draft: string | null;
  private readonly command = new ReadingCommand(this);

  constructor() {
    super();
    this.draft = null;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(properties: PropertyValues<this>) {
    if (properties.has("expanded") && !this.expanded) this.restart();
    if (this.options.choices.limit === 0) this.draft = null;
  }

  protected override render() {
    const { choices, name, blocked } = this.options;
    const { valid, whole, low, ready } = judge(this.entered, choices);
    const busy = this.command.pending;
    if (!this.expanded) return nothing;
    if (blocked)
      return html`<p class="printers-readings-target-note" role="note" data-error=${blocked}>${notices[blocked]}</p>`;
    return html`
      <form class="printers-readings-target-form" aria-label=${name} novalidate @submit=${this.submit} aria-busy=${busy}>
        ${choices.limit === 0 ? nothing : this.stepper(choices.limit, busy)}
        ${this.presets(choices.chips, valid ? whole : null, busy)}
        ${this.notes(choices.note, low ? choices.floor : null)}
        <div class="printers-readings-target-actions">
          <button class="printers-readings-target-action" type="button" @click=${this.cancel}>Cancel</button>
          ${
            ready
              ? html`<button type="submit" class="printers-readings-target-action primary" ?disabled=${busy}>${actionLabel(whole, this.value, this.unit)}</button>`
              : nothing
          }
        </div>
      </form>
    `;
  }

  private get entered() {
    const { choices } = this.options;
    return this.draft ?? String(choices.opens ?? choices.start);
  }

  private stepper(limit: number, busy: boolean) {
    const percent = this.unit === "%";
    return html`<div class="printers-readings-target-stepper">
      ${this.stepButton(-step, busy)}
      <label class="printers-readings-target-label">
        <input class="printers-readings-target-input" type="number" inputmode="numeric" min="0" max=${limit} .step=${"any"}
          .value=${live(this.entered)} aria-label=${percent ? "Fan speed in percent" : "Temperature in degrees"}
          @input=${this.enter}
        />
        <span class="printers-readings-target-unit" aria-hidden="true">${percent ? "%" : "°C"}</span>
      </label>
      ${this.stepButton(step, busy)}
    </div>`;
  }

  private stepButton(by: number, busy: boolean) {
    const label = `${by > 0 ? "Raise" : "Lower"} by ${step}${this.unit}`;
    return html`<button class="printers-readings-target-step" type="button" aria-label=${label} ?disabled=${busy}
      @click=${() => {
        const { choices } = this.options;
        this.draft = String(stepFrom(judge(this.entered, choices).whole, by, choices));
      }}>
      <svg class="printers-readings-line-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d=${by > 0 ? "M8 3.5v9M3.5 8h9" : "M3.5 8h9"} /></svg>
    </button>`;
  }

  private presets(chips: Choices["chips"], value: number | null, busy: boolean) {
    return html`<div class="printers-readings-target-chips">
      ${chips.map(
        (chip) => html`<button class="printers-readings-target-chip" type="button" aria-pressed=${chip.value === value}
        ?disabled=${busy} @click=${() => {
          this.draft = String(chip.value);
        }}>
        ${chip.color ? html`<i class=${`printers-readings-target-color${chip.value === value ? " pressed" : ""}`} style=${styleMap({ background: chip.color })} aria-hidden="true"></i>` : nothing}
        ${chip.label}
      </button>`,
      )}
      ${
        value != null && !chips.some((chip) => chip.value === value)
          ? html`<span class="printers-readings-target-chip custom">Custom</span>`
          : nothing
      }
    </div>`;
  }

  private notes(note: string, low: number | null) {
    const notice = this.command.notice;
    return html`
      <p class="printers-readings-target-note" role="note" data-error=${this.options.choices.limit === 0 ? "heaterFault" : "none"}>${note}</p>
      ${
        low == null
          ? nothing
          : html`<p class="printers-readings-target-note" role="note" data-error="belowFloor">
        Nothing between Off and ${low}°: it cannot hold a temperature below what is around it.
      </p>`
      }
      ${notice ? html`<p class="printers-readings-target-alert" role="alert" data-error=${noticeName(notice) ?? "refused"}>${notice}</p>` : nothing}
    `;
  }

  private enter(event: Event) {
    if (event.target instanceof HTMLInputElement) this.draft = event.target.value;
  }

  private restart() {
    this.draft = null;
    this.command.reset();
  }

  private cancel() {
    this.restart();
    this.dispatchEvent(new Event("printers-reading-target-cancel"));
  }

  private submit(event: SubmitEvent) {
    event.preventDefault();
    const { choices, kind, id, blocked } = this.options;
    const { whole, ready } = judge(this.entered, choices);
    if (blocked || !this.expanded || !ready) return;
    void this.command.send(this.run, { kind, id, target: whole }, () => {
      this.dispatchEvent(new Event("printers-reading-target-done"));
    });
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "printers-reading-target": ReadingTarget;
  }
}

customElements.define("printers-reading-target", ReadingTarget);
