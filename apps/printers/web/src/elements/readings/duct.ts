import { html, LitElement, nothing } from "lit";
import { noticeName, notices } from "../../fleet-data/requests";
import { ReadingCommand, type RunCommand } from "./command";
import { changed, type DuctView } from "./models";

const cooling = {
  mode: 0,
  label: "Cooling",
  name: "Exhaust",
  tone: "cool",
  detail: "Cooling: venting chamber air out",
  optionPath:
    "M12 2v20M9 4l3 3 3-3M9 20l3-3 3 3M3.3 7l17.4 10M3.3 17l17.4-10M4.7 10.3l3-.8-.8-3m10.2 11-.8-3 3-.8M4.7 13.7l3 .8-.8 3M17.1 6.5l-.8 3 3 .8",
  knobPath: "M8.5 3H3V13H8.5M6.5 8H14M11.5 10.5L14 8L11.5 5.5",
};
const heating = {
  mode: 1,
  label: "Heating",
  name: "Recirculate",
  tone: "heat",
  detail: "Heating: keeping warm air in",
  optionPath:
    "M12 22a7 7 0 0 0 7-7c0-3-2-5-3.5-6.5.4 2-.6 3-1.5 3.5C15 7 12 4 10 2c.5 4-1.5 6-3.2 8.5A8.2 8.2 0 0 0 5 15a7 7 0 0 0 7 7Z",
  knobPath: "M12.2 9.5A4.5 4.5 0 1 1 11 4.6M11.5 2V5H8.5",
};
const modes = [cooling, heating];
let nextDescription = 0;

class ReadingDuct extends LitElement {
  static override properties = {
    configuration: { attribute: false, hasChanged: changed },
    run: { attribute: false },
    variant: { attribute: false },
  };

  declare configuration: DuctView;
  declare run: RunCommand;
  declare variant: "options" | "toggle";
  private readonly command = new ReadingCommand(this);
  private readonly descriptionId = `printers-readings-duct-lock-${++nextDescription}`;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return this.variant === "toggle" ? this.toggle() : this.options();
  }

  private options() {
    const { duct, writable, idle } = this.configuration;
    const locked = writable && !idle;
    return html`<div class="printers-readings-duct-options">
      <p class="printers-readings-duct-label" aria-hidden="true">Air duct</p>
      <div class="printers-readings-duct-row" role="group" aria-label="Air duct">
        ${duct.modes.map((mode) => this.option(mode, locked))}
      </div>
      ${
        locked
          ? html`<p class="printers-readings-duct-note" id=${this.descriptionId}>${notices.airDuctIdleOnly}</p>`
          : this.alert()
      }
    </div>`;
  }

  private option(mode: number, locked: boolean) {
    const { duct, writable } = this.configuration;
    const option = modes.find((each) => each.mode === mode);
    return html`<button type="button" class=${`printers-readings-duct-option ${option?.tone ?? ""}`}
      aria-pressed=${mode === duct.mode} aria-label=${`Air duct: ${option?.label ?? `mode ${mode}`}`}
      aria-disabled=${locked} aria-describedby=${locked ? this.descriptionId : nothing}
      ?disabled=${!writable || this.command.pending} @click=${() => this.choose(mode)}>
      ${option ? icon(option.optionPath, "0 0 24 24") : nothing}${option?.label ?? `Mode ${mode}`}
    </button>`;
  }

  private toggle() {
    const { duct, writable } = this.configuration;
    const option = modes.find((each) => each.mode === duct.mode);
    const next = writable && modes.find((each) => each.mode !== duct.mode && duct.modes.includes(each.mode));
    const name = option?.name ?? `Mode ${duct.mode}`;
    const busy = this.command.pending;
    return html`<div class="printers-readings-duct-toggle">
      <div class="printers-readings-duct-toggle-row">
        <button
          type="button" class=${`printers-readings-duct-switch ${option?.tone ?? "unknown"}`}
          aria-label=${`Air duct: ${name}`} title=${next ? `Switch to ${next.name}` : nothing}
          aria-busy=${busy} ?disabled=${!next} @click=${() => {
            if (next) this.choose(next.mode);
          }}
        ><span class=${`printers-readings-duct-knob ${option?.tone ?? "unknown"}`}>${option ? icon(option.knobPath) : nothing}${busy ? spinner() : nothing}</span></button>
        <p class="printers-readings-duct-toggle-text">
          <strong class="printers-readings-duct-name">Air duct · ${name}</strong>
          ${option ? html`<small class="printers-readings-duct-detail">${option.detail}</small>` : nothing}
        </p>
      </div>${this.alert()}
    </div>`;
  }

  private choose(mode: number) {
    const { duct, writable, idle } = this.configuration;
    if (!writable || this.command.pending || mode === duct.mode || !duct.modes.includes(mode)) return;
    if (!idle) {
      if (this.variant === "toggle") this.command.refuse(notices.airDuctIdleOnly);
      return;
    }
    void this.command.send(this.run, { kind: "duct", mode });
  }

  private alert() {
    const notice = this.command.notice;
    return notice
      ? html`<p class="printers-readings-duct-alert" role="alert" data-error=${noticeName(notice) ?? "refused"}>${notice}</p>`
      : nothing;
  }
}

function icon(path: string, viewBox = "0 0 16 16") {
  return html`<svg class="printers-readings-line-icon duct" viewBox=${viewBox} width="16" height="16" aria-hidden="true"><path d=${path} /></svg>`;
}

function spinner() {
  return html`<svg class="printers-readings-line-icon printers-readings-duct-spinner" viewBox="0 0 24 24" aria-hidden="true">
    <path d="M2 12a10 10 0 0 1 10-10" />
    <animateTransform attributeName="transform" attributeType="XML" type="rotate" from="0" to="360" dur="0.8s" repeatCount="indefinite" />
  </svg>`;
}

declare global {
  interface HTMLElementTagNameMap {
    "printers-reading-duct": ReadingDuct;
  }
}

customElements.define("printers-reading-duct", ReadingDuct);
