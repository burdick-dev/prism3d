import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";
import type { jog } from "../../fleet-data/commands";
import type { availableControls } from "../../fleet-data/printers";
import { notices } from "../../fleet-data/requests";
import { message } from "./confirm";

export type Axis = Parameters<typeof jog>[2];
type Motion = NonNullable<ReturnType<typeof availableControls>["motion"]>;
interface MotionHost extends HTMLElement, ReactiveControllerHost {}
interface Arrow {
  readonly axis: Axis;
  readonly sign: 1 | -1;
  readonly name: string;
  readonly glyph: string;
  readonly area: string;
}

const arrows: readonly Arrow[] = [
  { axis: "y", sign: 1, name: "Y plus", glyph: "↑", area: "y-plus" },
  { axis: "x", sign: -1, name: "X minus", glyph: "←", area: "x-minus" },
  { axis: "x", sign: 1, name: "X plus", glyph: "→", area: "x-plus" },
  { axis: "y", sign: -1, name: "Y minus", glyph: "↓", area: "y-minus" },
  { axis: "z", sign: 1, name: "Z up", glyph: "↑", area: "z-up" },
  { axis: "z", sign: -1, name: "Z down", glyph: "↓", area: "z-down" },
  { axis: "e", sign: -1, name: "Retract", glyph: "↑", area: "e-up" },
  { axis: "e", sign: 1, name: "Extrude", glyph: "↓", area: "e-down" },
];

export function mayJog(motion: Motion, axis: Axis, distance: number) {
  return motion.steps.includes(Math.abs(distance)) && axisReady(motion, axis);
}

function axisReady(motion: Motion, axis: Axis) {
  return axis === "e" ? motion.can_extrude : motion.homed.includes(axis);
}

interface Pad {
  readonly motion: Motion;
  readonly busy: boolean;
  readonly disabled: boolean;
  readonly notice: string | null;
  jog(axis: Axis, distance: number): void;
  home(): void;
  clearNotice(): void;
}

export class MotionPanel implements ReactiveController {
  private open = false;
  private chosenStep: number | undefined;
  private observe: (() => void) | undefined;
  private panel: HTMLElement | undefined;

  constructor(private readonly host: MotionHost) {
    host.addController(this);
  }

  private readonly outside = (event: Event) => {
    if (event.target instanceof Node && !this.anchor()?.contains(event.target)) this.close();
  };

  private anchor() {
    return this.host.querySelector(".printers-controls-move");
  }

  private close(restore = false) {
    if (!this.open) return;
    this.open = false;
    this.host.ownerDocument.removeEventListener("pointerdown", this.outside);
    if (restore) this.anchor()?.querySelector("button")?.focus();
    this.host.requestUpdate();
  }

  reset() {
    this.close();
    this.chosenStep = undefined;
  }

  hostDisconnected() {
    this.open = false;
    this.chosenStep = undefined;
    this.host.ownerDocument.removeEventListener("pointerdown", this.outside);
    this.observe?.();
    this.observe = undefined;
    this.panel = undefined;
  }

  hostUpdated() {
    const panel = this.host.querySelector<HTMLElement>(".printers-controls-move-panel") ?? undefined;
    if (panel === this.panel) return;
    this.observe?.();
    this.panel = panel;
    this.observe = panel && observePlacement(panel, this.host.ownerDocument.defaultView);
  }

  private toggle(clearNotice: () => void) {
    clearNotice();
    if (this.open) return this.close();
    this.open = true;
    this.host.ownerDocument.addEventListener("pointerdown", this.outside);
    this.host.requestUpdate();
  }

  render(pad?: Pad) {
    if (!pad) {
      this.reset();
      return nothing;
    }
    const expanded = this.open && !pad.disabled;
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || !expanded) return;
      event.stopPropagation();
      this.close(true);
    };
    return html`<div class="printers-controls-move" @keydown=${onEscape}>
      <button class="printers-controls-move-open" type="button" aria-expanded=${expanded} ?disabled=${pad.disabled}
        @click=${() => this.toggle(pad.clearNotice)}>Move</button>
      ${expanded ? this.renderPad(pad) : nothing}
    </div>`;
  }

  private renderPad({ busy, motion, jog: move, home, notice }: Pad) {
    const step =
      motion.steps.find((each) => each === this.chosenStep) ??
      motion.steps.find((each) => each === 10) ??
      motion.steps[0] ??
      1;
    const homed = ["x", "y", "z"].every((axis) => motion.homed.includes(axis));
    return html`<div class="printers-controls-move-panel" role="dialog" aria-label="Move the toolhead">
      <h4 class="printers-controls-move-title">Move the toolhead</h4>
      <div class="printers-controls-move-pad">
        ${arrows.map((arrow) => arrowButton(arrow, motion, busy, () => move(arrow.axis, arrow.sign * step)))}
        <button type="button" aria-label="Home" class="printers-controls-move-arrow" ?data-home-first=${!homed}
          style="grid-area: home" aria-disabled=${busy || nothing} @click=${home}>
          <span aria-hidden="true">⌂</span>
        </button>
        <span class="printers-controls-move-axis" aria-hidden="true" style="grid-area: z">Z</span>
        <span class="printers-controls-move-axis" aria-hidden="true" style="grid-area: e">E</span>
      </div>
      ${motionNotes(motion, homed)}
      <fieldset class="printers-controls-move-steps">
        <legend class="printers-controls-move-legend">Step (mm)</legend>
        ${motion.steps.map(
          (size) => html`
            <button type="button" class="printers-controls-move-step" aria-pressed=${size === step} @click=${() => {
              this.chosenStep = size;
              this.host.requestUpdate();
            }}>${size}</button>`,
        )}
      </fieldset>
      ${message(notice)}
    </div>`;
  }
}

function arrowButton(arrow: Arrow, motion: Motion, busy: boolean, send: () => void) {
  return html`<button type="button" class="printers-controls-move-arrow" aria-label=${arrow.name} style=${`grid-area: ${arrow.area}`}
    ?disabled=${!axisReady(motion, arrow.axis)} aria-disabled=${busy || nothing} @click=${send}>
    <span aria-hidden="true">${arrow.glyph}</span>
  </button>`;
}

function motionNotes(motion: Motion, homed: boolean) {
  const heat =
    motion.extrude_from == null ? "the nozzle hot enough to extrude" : `the nozzle at ${motion.extrude_from}° or more`;
  return html`
    ${homed ? nothing : html`<p class="printers-controls-move-note">${notices.notHomed}</p>`}
    ${motion.can_extrude ? nothing : html`<p class="printers-controls-move-note">Extrude and retract need ${heat}.</p>`}`;
}

/** Start above the anchor, flip if needed, and keep the panel inside the viewport. */
function observePlacement(panel: HTMLElement, view: Window | null) {
  const anchor = panel.parentElement;
  if (!anchor || !view) return undefined;
  const edge = 8;
  const measure = () => {
    const { top, bottom, left, width } = anchor.getBoundingClientRect();
    const centered = left + (width - panel.offsetWidth) / 2;
    const clamped = Math.max(edge, Math.min(centered, view.innerWidth - edge - panel.offsetWidth));
    const above = top - 2 * edge;
    const below = view.innerHeight - bottom - 2 * edge;
    const flipped = panel.scrollHeight > above && below > above;
    panel.toggleAttribute("data-below", flipped);
    panel.style.setProperty("--shift", `${clamped - centered}px`);
    panel.style.setProperty("--room", `${Math.max(0, Math.floor(flipped ? below : above))}px`);
  };
  measure();
  view.addEventListener("resize", measure);
  const observer = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(measure);
  observer?.observe(panel);
  return () => {
    view.removeEventListener("resize", measure);
    observer?.disconnect();
  };
}
