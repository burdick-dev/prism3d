import { html, nothing, svg } from "lit";
import { styleMap } from "lit/directives/style-map.js";
import { gaps, hasReading, nearestReading, runs, sampleValue, stamp, tick, ticks, trace } from "./chart-data";
import type { History, HistoryUnit } from "./history-data";

const HEIGHT = 128;
const LEFT = 38;
const TOP = 8;
const BOTTOM = 110;

interface ChartView {
  readonly history: History;
  readonly width: number;
  readonly name: string;
  readonly unit: HistoryUnit;
  readonly hasTargets: boolean;
  readonly pointer: number | undefined;
  readonly pointAt: (event: PointerEvent) => void;
  readonly clearPointer: () => void;
}

export function pointerOffset(event: PointerEvent) {
  const source = event.currentTarget;
  if (!source || !("getBoundingClientRect" in source) || typeof source.getBoundingClientRect !== "function") {
    return undefined;
  }
  const box: DOMRect = source.getBoundingClientRect();
  return (event.clientX - box.left - LEFT) / Math.max(1, box.width - LEFT);
}

/** Pixel coordinates keep the text the same size on a phone's wider sheet. */
function plot({ history, width, unit }: ChartView) {
  const values = history.points.flatMap(({ value, target }) => [value, target]).filter((value) => value !== null);
  const axis = ticks(values, unit === "%");
  const low = axis[0] ?? 0;
  const high = axis.at(-1) ?? 100;
  const span = Math.max(1, history.to - history.from);
  return {
    axis,
    span,
    center: (LEFT + width) / 2,
    x: (at: number) => LEFT + ((at - history.from) / span) * (width - LEFT),
    y: (value: number) => BOTTOM - ((value - low) / Math.max(1, high - low)) * (BOTTOM - TOP),
  };
}

type Plot = ReturnType<typeof plot>;

/** Color bands over each gap; label the widest on whichever side has room. */
function noReadings(history: History, { x, center }: Plot) {
  const bands = gaps(history.points, history.to).map(([from, to]): [number, number] => [x(from), x(to)]);
  const widest = bands.reduce<[number, number] | undefined>(
    (best, band) => (!best || band[1] - band[0] > best[1] - best[0] ? band : best),
    undefined,
  );
  const middle = widest ? (widest[0] + widest[1]) / 2 : undefined;
  return svg`
    ${bands.map(
      ([from, to]) => svg`<rect class="printers-history-gap"
      x=${Math.min(from, (from + to) / 2 - 2)} y="0" width=${Math.max(4, to - from)} height=${BOTTOM}></rect>`,
    )}
    ${
      middle === undefined
        ? nothing
        : svg`<text class="printers-history-tick printers-history-gap-label"
          x=${middle > center ? middle - 6 : middle + 6} y=${TOP + 6}
          text-anchor=${middle > center ? "end" : "start"}>No readings</text>`
    }
  `;
}

function axes({ history, unit, width }: ChartView, { x, y, axis, span, center }: Plot) {
  return svg`
    ${axis.map(
      (value) => svg`
      <line class="printers-history-grid" x1=${LEFT} x2=${width} y1=${y(value)} y2=${y(value)}></line>
      <text class="printers-history-tick" x=${LEFT - 6} y=${y(value)} dy="0.35em" text-anchor="end">${value}${unit}</text>
    `,
    )}
    <text class="printers-history-tick" x=${x(history.from)} y=${HEIGHT - 2}>${tick(history.from, span)}</text>
    <text class="printers-history-tick" x=${center} y=${HEIGHT - 2} text-anchor="middle">${tick(history.from + span / 2, span)}</text>
    <text class="printers-history-tick" x=${width} y=${HEIGHT - 2} text-anchor="end">now</text>
  `;
}

function traces({ history, unit }: ChartView, { x, y }: Plot) {
  const targets = history.points.map(({ at, target }) => ({ at, value: target, target: null }));
  return svg`
    ${runs(targets).map((run) => svg`<path class="printers-history-target" d=${trace(run, x, y, true)}></path>`)}
    ${runs(history.points).map((run) => {
      const [first] = run;
      return run.length === 1 && first
        ? svg`<circle class="printers-history-lone" cx=${x(first.at)} cy=${y(first.value)} r="2"></circle>`
        : svg`<path class="printers-history-reading" d=${trace(run, x, y, unit === "%")}></path>`;
    })}
  `;
}

interface Hover {
  readonly x: number;
  readonly y: number;
  readonly time: string;
  readonly reading: string;
  readonly target: string;
}

function hoverAt(view: ChartView, { span, x, y }: Plot): Hover | undefined {
  if (view.pointer === undefined) return undefined;
  const point = nearestReading(view.history.points.filter(hasReading), view.history.from + span * view.pointer);
  if (!point) return undefined;
  return {
    x: x(point.at),
    y: y(point.value),
    time: stamp(point.at, span),
    reading: sampleValue(point.value, view.unit),
    target: point.target === null ? "" : ` · target ${sampleValue(point.target, view.unit)}`,
  };
}

function tooltip(hover: Hover, center: number) {
  const position = {
    left: `${hover.x}px`,
    top: `${hover.y}px`,
    "--history-tip-x": hover.x > center ? "calc(-100% - 0.625rem)" : "0.625rem",
    "--history-tip-y": hover.y > BOTTOM / 2 ? "calc(-100% - 0.6875rem)" : "0.6875rem",
  };
  return html`<div class="printers-history-tip" style=${styleMap(position)} aria-hidden="true">
    <small class="printers-history-tip-time">${hover.time}</small>
    <strong class="printers-history-tip-value">${hover.reading}${hover.target}</strong>
  </div>`;
}

function sampleTable({ history, name, unit, hasTargets }: ChartView, span: number) {
  // The wrapper hides the caption too, which is laid out outside the table's own box.
  return html`<div class="printers-history-visually-hidden">
    <table>
      <caption>${name} history</caption>
      <thead>
        <tr>
          <th scope="col">Time</th>
          <th scope="col">${name}</th>
          ${hasTargets ? html`<th scope="col">Target</th>` : nothing}
        </tr>
      </thead>
      <tbody>
        ${history.points.filter(hasReading).map(
          ({ at, value, target }) => html`
          <tr>
            <th scope="row">${stamp(at, span)}</th>
            <td>${sampleValue(value, unit)}</td>
            ${hasTargets ? html`<td>${target === null ? "None" : sampleValue(target, unit)}</td>` : nothing}
          </tr>
        `,
        )}
      </tbody>
    </table>
  </div>`;
}

export function historyChart(view: ChartView) {
  const geometry = plot(view);
  const hover = hoverAt(view, geometry);
  return html`
    <svg class="printers-history-svg" role="img" aria-label=${`${view.name} history chart`}
      width=${view.width} height=${HEIGHT}
      @pointermove=${view.pointAt} @pointerdown=${view.pointAt} @pointerleave=${view.clearPointer}>
      ${axes(view, geometry)}
      ${noReadings(view.history, geometry)}
      ${traces(view, geometry)}
      ${
        hover
          ? svg`<line class="printers-history-crosshair" x1=${hover.x} x2=${hover.x} y1="0" y2=${BOTTOM}></line>
            <circle class="printers-history-highlight" cx=${hover.x} cy=${hover.y} r="5"></circle>`
          : nothing
      }
      <rect class="printers-history-hit" x=${LEFT} y="0" width=${Math.max(0, view.width - LEFT)} height=${BOTTOM}></rect>
    </svg>
    ${hover ? tooltip(hover, geometry.center) : nothing}
    ${sampleTable(view, geometry.span)}
  `;
}
