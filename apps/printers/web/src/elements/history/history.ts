import { ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import { createRef, ref } from "lit/directives/ref.js";
import { historyChart, pointerOffset } from "./chart";
import { hasReading } from "./chart-data";
import {
  type History,
  type HistoryRange,
  type HistoryUnit,
  type HistoryView,
  historyResource,
  historyView,
} from "./history-data";
import "./history.css";

const RANGES: readonly { range: HistoryRange; label: string }[] = [
  { range: "6h", label: "6 h" },
  { range: "24h", label: "24 h" },
  { range: "48h", label: "48 h" },
  { range: "7d", label: "7 d" },
];

class PrintersHistory extends LitElement {
  static override properties = {
    printerId: { attribute: "printer-id" },
    series: {},
    name: {},
    unit: {},
  };

  declare printerId: string | null;
  declare series: string | null;
  declare name: string | null;
  declare unit: HistoryUnit | null;

  private readonly resource = new ResourceController<History>(this);
  private readonly printButton = createRef<HTMLButtonElement>();
  private readonly dayButton = createRef<HTMLButtonElement>();
  private range: HistoryRange = "print";
  private watchedRange: HistoryRange | undefined;
  private session: Session | null = null;
  private view: HistoryView = { status: "loading" };
  private focusDay = false;
  private width = 300;
  private pointer: number | undefined;
  private size: ResizeObserver | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    const measure = () => {
      const width = this.clientWidth;
      if (width <= 0 || width === this.width) return;
      this.width = width;
      this.requestUpdate();
    };
    measure();
    if (typeof ResizeObserver !== "undefined") {
      this.size = new ResizeObserver(measure);
      this.size.observe(this);
    }
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.size?.disconnect();
    this.size = undefined;
    this.resource.use(undefined, undefined);
    this.watchedRange = undefined;
    this.range = "print";
    this.view = { status: "loading" };
    this.session = null;
    this.pointer = undefined;
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    if (!this.isConnected) return;
    const runtime = runtimeFor(this.ownerDocument);
    if (changed.has("printerId") || changed.has("series")) {
      this.watchedRange = undefined;
      this.view = { status: "loading" };
      this.pointer = undefined;
    }
    if (runtime.session !== this.session) {
      this.session = runtime.session;
      this.view = { status: "loading" };
      this.pointer = undefined;
    }
    this.readRange(runtime);
    // The API's "print" answer already spans 24 h without a job. Choose the explicit range
    // so that a job starting later is offered without replacing the graph unasked.
    if (this.range === "print" && this.view.data?.job_started === null) {
      this.range = "24h";
      this.pointer = undefined;
      this.readRange(runtime);
    }
    this.focusDay = !this.hasJob && this.printButton.value === this.ownerDocument.activeElement;
  }

  protected override updated() {
    if (this.focusDay) this.dayButton.value?.focus();
  }

  private readRange(runtime: ReturnType<typeof runtimeFor>) {
    if (this.watchedRange !== this.range) {
      this.watchedRange = this.range;
      const { printerId, series } = this;
      if (printerId && series) this.resource.use(runtime, historyResource(printerId, series, this.range));
      else this.resource.use(undefined, undefined);
    }
    this.view = historyView(this.resource.value, this.view.data);
  }

  private get hasJob() {
    return this.view.data?.job_started != null;
  }

  private select(range: HistoryRange) {
    if (range === this.range) return;
    this.range = range;
    this.pointer = undefined;
    this.requestUpdate();
  }

  private rangeButton(range: HistoryRange, label: string) {
    const selection = this.range === "print" && !this.hasJob ? "24h" : this.range;
    return html`<button type="button" class="printers-history-range-button"
      ${range === "print" ? ref(this.printButton) : range === "24h" ? ref(this.dayButton) : nothing}
      aria-pressed=${selection === range ? "true" : "false"} @click=${() => this.select(range)}>${label}</button>`;
  }

  private showPointer = (event: PointerEvent) => {
    this.pointer = pointerOffset(event);
    this.requestUpdate();
  };

  private clearPointer = () => {
    this.pointer = undefined;
    this.requestUpdate();
  };

  protected override render() {
    const { data } = this.view;
    const unit = this.unit === "%" ? "%" : "°";
    const name = this.name ?? this.series ?? "Readings";
    const hasTargets = data?.points.some((point) => point.target !== null) ?? false;
    const state = this.view.status === "ready" && !data?.points.some(hasReading) ? "empty" : this.view.status;
    return html`<section class="printers-history-section" aria-label="History" data-history-state=${state}>
      <div class="printers-history-head">
        <h5 class="printers-history-heading">History</h5>
        <fieldset class="printers-history-range">
          <legend class="printers-history-visually-hidden">Range</legend>
          ${this.hasJob ? this.rangeButton("print", "This print") : nothing}
          ${RANGES.map(({ range, label }) => this.rangeButton(range, label))}
        </fieldset>
      </div>
      ${statusNote(state)}
      <div class="printers-history-chart">
        ${
          data
            ? historyChart({
                history: data,
                hasTargets,
                unit,
                name,
                width: this.width,
                pointer: this.pointer,
                pointAt: this.showPointer,
                clearPointer: this.clearPointer,
              })
            : nothing
        }
      </div>
      ${hasTargets ? legend(name) : nothing}
      ${data?.stats ? historyStats(data.stats, unit) : nothing}
    </section>`;
  }
}

function statusNote(state: HistoryView["status"] | "empty") {
  switch (state) {
    case "loading":
      return html`<p class="printers-history-note" role="status">Loading history…</p>`;
    case "empty":
      return html`<p class="printers-history-note" role="status">No readings yet.</p>`;
    case "stale":
      return html`<p class="printers-history-note" role="alert">Could not refresh history. The readings shown may be out of date.</p>`;
    case "failed":
      return html`<p class="printers-history-note" role="alert">Could not read history.</p>`;
    case "signed-out":
      return html`<p class="printers-history-note" role="status">Sign in to see history.</p>`;
    case "not-installed":
      return html`<p class="printers-history-note" role="status">Printers is not installed.</p>`;
    case "unavailable":
      return html`<p class="printers-history-note" role="alert">Printer history is unavailable.</p>`;
    case "ready":
    case "retained":
      return nothing;
    default: {
      const unhandled: never = state;
      return unhandled;
    }
  }
}

function legend(name: string) {
  return html`<ul class="printers-history-legend" aria-hidden="true">
    <li class="printers-history-legend-item"><i class="printers-history-legend-target"></i>Target</li>
    <li class="printers-history-legend-item"><i class="printers-history-legend-reading"></i>${name}</li>
  </ul>`;
}

function historyStats(stats: NonNullable<History["stats"]>, unit: HistoryUnit) {
  const values = [
    ["Now", stats.now],
    ["Avg", stats.avg],
    ["Min", stats.min],
    ["Max", stats.max],
  ] as const;
  return html`<dl class="printers-history-stats">
    ${values.map(
      ([name, value]) => html`
      <div class="printers-history-stat">
        <dt class="printers-history-stat-name">${name}</dt>
        <dd class="printers-history-stat-value">${Math.round(value)}${unit}</dd>
      </div>
    `,
    )}
  </dl>`;
}

export { PrintersHistory as element };
