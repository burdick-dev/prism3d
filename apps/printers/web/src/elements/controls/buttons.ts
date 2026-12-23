import { html, nothing, type ReactiveController, type ReactiveControllerHost, svg } from "lit";
import type { Control, Printer } from "../../fleet-data/printers";
import type { PlugState, PowerView } from "./power";

interface TooltipHost extends HTMLElement, ReactiveControllerHost {}
type PowerIcon = "on" | "off" | "unavailable" | "pending";
type Transport = "pause" | "resume";

interface IconButton {
  readonly label: string;
  readonly hint: string;
  readonly icon: ReturnType<typeof svg>;
  readonly disabled: boolean;
  readonly checked?: boolean;
  click(): void;
}

let sequence = 0;

/** The tooltip describes the action without changing the button's accessible name. */
export class IconTooltip implements ReactiveController {
  private readonly id = `printers-controls-tooltip-${++sequence}`;
  private label: string | undefined;
  private hovered = false;
  private focused = false;
  private document: Document | undefined;

  constructor(private readonly host: TooltipHost) {
    host.addController(this);
  }

  private show(hovered: boolean, focused: boolean) {
    this.hovered = hovered;
    this.focused = focused;
    if (hovered || focused) {
      this.document = this.host.ownerDocument;
      this.document.addEventListener("keydown", this.escape);
    } else this.unlisten();
    this.host.requestUpdate();
  }

  private readonly escape = (event: KeyboardEvent) => {
    if (event.key === "Escape") this.show(false, false);
  };

  hostDisconnected() {
    this.hovered = this.focused = false;
    this.unlisten();
  }

  private unlisten() {
    this.document?.removeEventListener("keydown", this.escape);
    this.document = undefined;
  }

  render(button?: IconButton) {
    if ((!button || button.disabled || this.label !== button.label) && (this.hovered || this.focused)) {
      this.show(false, false);
    }
    this.label = button?.label;
    if (!button) return nothing;
    return this.button(button);
  }

  private button({ label, hint, icon, checked, disabled, click }: IconButton) {
    const enter = (event: PointerEvent) => this.show(!disabled && event.pointerType !== "touch", this.focused);
    const leave = () => this.show(false, this.focused);
    const focus = (event: FocusEvent) => {
      this.show(
        this.hovered,
        event.currentTarget instanceof HTMLElement && event.currentTarget.matches(":focus-visible"),
      );
    };
    return html`
      <span class="printers-controls-icon-action" @pointerenter=${enter} @pointerleave=${leave}>
        <button type="button" class="printers-controls-icon-button" aria-label=${label} aria-describedby=${this.id}
          role=${checked === undefined ? nothing : "switch"} aria-checked=${checked ?? nothing} ?disabled=${disabled}
          @focus=${focus} @blur=${() => this.show(this.hovered, false)} @pointerdown=${() => this.show(false, false)}
          @click=${() => {
            this.show(false, false);
            click();
          }}>${icon}</button>
        <span class="printers-controls-tooltip" id=${this.id} role="tooltip"
          ?data-device=${checked !== undefined} ?hidden=${disabled || (!this.hovered && !this.focused)}>${hint}</span>
      </span>`;
  }
}

const transportPaths = {
  Pause: "M4.5 3h2.7v12H4.5zm6.3 0h2.7v12h-2.7z",
  Resume: "M5.5 2.6v12.8L15 9z",
  Stop: "M3.5 3.5h11v11h-11z",
};

function transportIcon(label: keyof typeof transportPaths) {
  const size = label === "Stop" ? 18 : 22;
  return svg`<svg aria-hidden="true" width=${size} height=${size} viewBox="0 0 18 18">
    <path d=${transportPaths[label]} fill="currentColor"></path>
  </svg>`;
}

export function transportButtons(
  tooltip: IconTooltip,
  action: Transport | undefined,
  disabled: boolean,
  send: (action: Control) => void,
  confirm: (event: Event) => void,
) {
  if (!action) {
    tooltip.render();
    return nothing;
  }
  const label = action === "pause" ? "Pause" : "Resume";
  return html`<div class="printers-controls-transport">
    ${tooltip.render({ label, hint: `${label} print`, disabled, icon: transportIcon(label), click: () => send(action) })}
    <button type="button" class="printers-controls-stop secondary" ?disabled=${disabled} @click=${confirm}>
      ${transportIcon("Stop")} Stop
    </button>
  </div>`;
}

export function lightButton(
  tooltip: IconTooltip,
  printer: Printer | undefined,
  disabled: boolean,
  send: (action: Control) => void,
) {
  if (!printer) return tooltip.render();
  const on = printer.light_on === true;
  return tooltip.render({
    label: `Light on ${printer.name}`,
    hint: on ? "Turn light off" : "Turn light on",
    icon: bulb(on),
    checked: on,
    disabled,
    click: () => send(on ? "light_off" : "light_on"),
  });
}

function bulb(on: boolean) {
  return svg`<svg aria-hidden="true" width="22" height="22" viewBox="0 0 16 16" fill="none"
    stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round">
    <path d="M5.5 10.5a4 4 0 1 1 5 0V12h-5z" fill=${on ? "var(--light-on)" : "none"}></path>
    <path d="M6 14h4"></path>
    ${on ? svg`<path d="M8 .65v.7M1.7 2.9l.85.65m10.9 0 .85-.65M.75 7h.85m12.8 0h.85"></path>` : nothing}
  </svg>`;
}

function powerIcon(variant: PowerIcon) {
  const bolt = "M14 3 4 14h7l-1 7 10-12h-7l1-6Z";
  const paths = {
    on: bolt,
    off: bolt,
    unavailable: "m10 8 4-5-1 6h7l-4 5m-2 3-4 4 1-7H4l3-4M3 3l18 18",
    pending: "M12 3a9 9 0 1 1-9 9",
  };
  return svg`<svg aria-hidden="true" class="printers-controls-power-icon" viewBox="0 0 24 24" fill="none"
    stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
    <path class="printers-controls-power-glyph" d=${paths[variant]} data-variant=${variant}></path>
  </svg>`;
}

function plugButton(
  name: string,
  state: PlugState,
  busy: boolean,
  pending: PlugState | undefined,
  click: (event: Event) => void,
) {
  const icon = pending ? "pending" : state;
  const text = pending ? `Turning ${pending}…` : `Power: ${state}`;
  return html`
    <button class="printers-controls-power-switch" type="button" role="switch" aria-label=${`Plug power for ${name}`}
      aria-checked=${state === "on"} aria-busy=${pending !== undefined} aria-disabled=${busy} @click=${click}>
      ${powerIcon(icon)} <span>${text}</span>
    </button>`;
}

function powerLabel({ plug, draw }: PowerView) {
  const icon = plug ?? (draw ? "off" : "unavailable");
  const text =
    plug === "unavailable" ? "Plug unavailable" : plug ? `Power: ${plug}` : draw ? "Power draw" : "Power unavailable";
  return html`<span class="printers-controls-power-label" role="status" data-state=${plug ?? icon}>${powerIcon(icon)} ${text}</span>`;
}

export function powerButton(
  name: string,
  power: PowerView | undefined,
  editable: boolean,
  busy: boolean,
  pending: PlugState | undefined,
  click: (event: Event) => void,
) {
  if (!power?.plug && !power?.meter) return nothing;
  return html`<div class="printers-controls-power">
    ${editable && power.target ? plugButton(name, power.target.state, busy, pending, click) : powerLabel(power)}
    ${power.draw ? html`<span class="printers-controls-power-draw">${power.draw}</span>` : nothing}
  </div>`;
}
