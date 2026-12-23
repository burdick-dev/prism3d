import { html, nothing, svg } from "lit";

// The color bands print from the bottom up while a model reads; the reduced-motion mark is still.
const bands = [
  { x: 8.88, d: "M10.793 43.593h26.414l1.913 3.417H8.88Z", fill: "#8e4ec6" },
  { x: 11.521, d: "M13.435 38.877h21.13l1.914 3.416H11.521Z", fill: "#0090ff" },
  { x: 14.163, d: "M16.076 34.16h15.848l1.913 3.417H14.163Z", fill: "#30a46c" },
  { x: 16.804, d: "M18.717 29.443h10.566l1.913 3.417H16.804Z", fill: "#ffc53d" },
  { x: 19.445, d: "M21.359 24.727h5.282l1.914 3.416h-9.11Z", fill: "#f76b15" },
  { x: 22.087, d: "M24 20.01 25.913 23.427h-3.826Z", fill: "#e5484d" },
];

function printBand(band: (typeof bands)[number], layer: number) {
  // Each band wipes in over 0.3 s; all clear after the hold at 2.6 s.
  const keyTimes = layer === 0 ? "0;0.1;1" : `0;${layer / 10};${(layer + 1) / 10};1`;
  const values = layer === 0 ? "0 1;1 1;1 1" : "0 1;0 1;1 1;1 1";
  return svg`<g transform=${`translate(${band.x} 0)`}>
    <g>
      <animateTransform attributeName="transform" type="scale" values=${values} keyTimes=${keyTimes}
        dur="3s" repeatCount="indefinite" />
      <animate attributeName="opacity" values="1;1;0" keyTimes="0;0.867;1" dur="3s" repeatCount="indefinite" />
      <path transform=${`translate(${-band.x} 0)`} d=${band.d} fill=${band.fill}></path>
    </g>
  </g>`;
}

function mark(animated: boolean) {
  return html`<svg class=${animated ? "filament-invoice-mark-moving" : "filament-invoice-mark-still"}
    viewBox="0 0 48 49" width="48" height="48" aria-hidden="true">
    ${bands.map((band, layer) => (animated ? printBand(band, layer) : svg`<path d=${band.d} fill=${band.fill}></path>`))}
    <g fill="currentColor">
      <path d="M15.6 7.56H24v9.45ZM24 7.56h8.4L24 17.01Z"></path>
      <rect x="18.225" width="11.55" height="6.3" rx="1.68"></rect>
      ${
        animated
          ? svg`<animateTransform attributeName="transform" type="translate" dur="3s" repeatCount="indefinite"
        keyTimes="0;0.1;0.2;0.3;0.4;0.5;0.55;0.867;1"
        values="0 23.585;0 23.585;0 18.868;0 14.151;0 9.434;0 4.717;0 0;0 0;0 23.585" />`
          : nothing
      }
    </g>
  </svg>`;
}

export function readingMark(title: string) {
  return html`<div class="filament-invoice-mark" role="progressbar" aria-label=${title}>${mark(false)}${mark(true)}</div>`;
}
