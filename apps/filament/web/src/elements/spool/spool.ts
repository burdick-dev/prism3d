import { type BrowserRuntime, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { SpoolReadError, type SpoolReading, spoolReading } from "../../spool-resource";
import "./spool.css";

const decimal = new Intl.NumberFormat("en", { maximumFractionDigits: 0 });

/** Stock, not printer telemetry. A printer host supplies only a matched code and an optional material label. */
class FilamentSpool extends LitElement {
  static override properties = {
    code: { attribute: "spool-code" },
    materialLabel: { attribute: "material-label" },
    view: { attribute: "view" },
    runtime: { attribute: false },
    snapshot: { attribute: false },
  };

  declare code: string | undefined;
  declare materialLabel: string | undefined;
  declare view: "weight" | undefined;
  declare runtime: BrowserRuntime | undefined;
  /** Same-owner React Weight card during #558: its existing verified page read also drives its edit form. */
  declare snapshot: SpoolReading | undefined;
  private readonly spool = new ResourceController<SpoolReading | null>(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("code") && !changes.has("runtime") && !changes.has("snapshot")) return;
    const code = this.code?.trim().toUpperCase();
    const read = code && !this.snapshot;
    this.spool.use(
      read ? (this.runtime ?? runtimeFor(this.ownerDocument)) : undefined,
      read ? spoolReading(code) : undefined,
    );
  }

  protected override render() {
    const { snapshot } = this;
    if (this.view === "weight" && snapshot && snapshot.code === this.code) return inWeightCard(snapshot);
    const value = this.spool.value;
    if (!value) return missing();
    switch (value.status) {
      case "ready":
        return value.data ? this.show(value.data) : missing();
      case "loading":
        return html`<p role="status" aria-label="Loading spool">Looking for its spool…</p>`;
      case "not-installed":
        return html`<p role="status" aria-label="Filament not installed">Filament is not installed.</p>`;
      case "signed-out":
        return denied();
      case "failed":
        if (value.error instanceof SpoolReadError && [401, 403].includes(value.error.status)) return denied();
        return this.failed(value.data);
    }
  }

  private retry() {
    this.spool.retry();
  }

  private failed(data: SpoolReading | null | undefined) {
    const label = data ? "Spool may be out of date" : "Spool unavailable";
    return html`<p role="alert" aria-label=${label}>${label}.</p>
      <button type="button" class="filament-spool-action" @click=${this.retry}>Try again</button>
      ${data ? this.show(data) : nothing}`;
  }

  private show(spool: SpoolReading) {
    return this.view === "weight" ? inWeightCard(spool) : this.inPrinterSlot(spool);
  }

  private inPrinterSlot({ code, color, grams }: SpoolReading) {
    return html`
      <p>
        <span class="filament-spool-color">${color ?? this.materialLabel ?? "Spool"}</span>
        <span class="filament-spool-code"> · ${code}</span> · ${remaining(grams)} left
      </p>
      <a class="filament-spool-action" href=${`/filament/spools/${encodeURIComponent(code)}`}>Open spool →</a>
    `;
  }
}

function remaining(grams: number) {
  return html`<data aria-label="Remaining weight" value=${String(grams)}>${decimal.format(grams)} g</data>`;
}

function inWeightCard({ grams, startingGrams, archived }: SpoolReading) {
  const percent = startingGrams ? Math.round(Math.min(1, grams / startingGrams) * 100) : 0;
  return html`<p class="filament-spool-reading">
    <strong class="filament-spool-weight">${remaining(grams)}</strong>
    left of ${decimal.format(startingGrams)} g${archived ? "" : ` · ${percent}%`}
  </p>`;
}

function denied() {
  return html`<p role="status" aria-label="Spool access required">You do not have access to this spool.</p>`;
}

function missing() {
  return html`<p role="status" aria-label="Spool not found">Spool not found.</p>`;
}

export { FilamentSpool as element };
