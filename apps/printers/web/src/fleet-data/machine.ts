import { html, type SVGTemplateResult, svg } from "lit";
import type { Drawing } from "./printers";

/** The workshop's own machine illustrations carry no maker's mark. */
export function machine(drawing: Drawing, size = 88, cssClass = "machine") {
  return html`<svg class=${cssClass} width=${size} height=${Math.round((size * 66) / 88)}
    viewBox="0 0 88 66" fill="none" aria-hidden="true" data-drawing=${drawing}>
    ${drawings[drawing]()}
  </svg>`;
}

function enclosure() {
  return svg`<rect x="17.875" y="5.5" width="52.25" height="55" rx="4.125" fill="#36312E" />
    <rect x="22.55" y="11" width="42.9" height="44.55" rx="1.1" stroke="#BE8058" stroke-width="1.1" />
    <path d="M28.325 46.75H59.675" stroke="#BE8058" stroke-width="1.1" stroke-linecap="square" />`;
}

const drawings: Record<Drawing, () => SVGTemplateResult> = {
  toolchanger: () => svg`${enclosure()}
    ${[32.45, 39.05, 45.65, 52.25].map((x) => svg`<rect x=${x} y="17.875" width="3.3" height="3.3" fill="#BE8058" />`)}`,
  enclosed: () => svg`${enclosure()}
    <path d="M27.5 19.25H60.5" stroke="#BE8058" stroke-width="1.1" stroke-linecap="square" />
    <rect x="42.35" y="17.6" width="3.3" height="4.4" fill="#BE8058" />`,
  single:
    () => svg`<rect x="12.75" y="9.75" width="62.5" height="46.5" rx="5.25" fill="#E8E2D8" stroke="#9E4524" stroke-width="1.5" />
    <rect x="39" y="18" width="10" height="10" rx="2" fill="#9E4524" />
    <rect x="26" y="44" width="36" height="2" rx="1" fill="#9E4524" />`,
  "open-frame":
    () => svg`<path d="M26 56V8H62V56M26 22H62" stroke="#9E4524" stroke-width="1.5" stroke-linecap="round" />
    <rect x="39" y="19" width="10" height="9" rx="2" fill="#9E4524" />
    <rect x="18" y="50" width="52" height="4" rx="2" fill="#E8E2D8" stroke="#9E4524" stroke-width="1.5" />
    <path d="M14 58H74" stroke="#9E4524" stroke-width="1.5" stroke-linecap="round" />`,
  "open-toolchanger":
    () => svg`<rect x="12.75" y="7.75" width="62.5" height="50.5" rx="4" stroke="#9E4524" stroke-width="1.5" />
    <path d="M12.75 16.5H75.25" stroke="#9E4524" stroke-width="1.5" />
    ${[20, 30, 40, 50, 60].map((x) => svg`<rect x=${x} y="11" width="6" height="4" rx="1" fill="#9E4524" />`)}
    <rect x="40" y="16.5" width="8" height="8" rx="1.5" fill="#9E4524" />
    <rect x="20" y="46" width="48" height="3" rx="1.5" fill="#E8E2D8" stroke="#9E4524" stroke-width="1.2" />`,
};
