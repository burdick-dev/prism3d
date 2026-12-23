import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { peakText, targetText } from "../data/assisted";
import { type DryingRun, measured, runSource, runTitle, runValue, shortDay, span } from "../data/drying";
import { readValue } from "../data/query";
import type { Spool } from "../data/spools";
import { banner, uniqueId } from "../ui";
import { DryingElement } from "./editor";
import { LiveClock } from "./live-clock";
import { historyResource } from "./stock";
import { dryingClass, linkClass } from "./styles";
import "./edit-drying";
import "./record-drying";
import "./review-session";

type HistoryEntry = { place: { code: string; name: string }; id: string };
type View = { kind: "record" } | { kind: "edit"; run: DryingRun } | { kind: "automatic"; entry: HistoryEntry };

class DryingHistory extends DryingElement {
  static override properties = { code: { type: String }, narrow: { type: Boolean } };

  declare code: string;
  declare narrow: boolean;
  private readonly spool = new ResourceController<Spool | null>(this);
  private readonly clock = new LiveClock(this);
  private readonly titleId = uniqueId("drying-title");
  private view: View | null = null;
  private session: typeof this.runtime.session = null;

  protected override willUpdate(changed: PropertyValues<this>) {
    if (changed.has("code")) this.spool.use(this.runtime, this.code ? historyResource(this.code) : undefined);
    if (changed.has("code") || this.session !== this.runtime.session) this.view = null;
    this.session = this.runtime.session;
    this.clock.use(Boolean(readValue(this.spool.value).value?.drying.some((run) => run.hours === null)));
  }

  private open(view: View | null) {
    this.view = view;
    this.requestUpdate();
  }

  private readonly close = () => this.open(null);

  private automatic(run: DryingRun, canCorrect: boolean) {
    const readings = measured(run.session_peak_watts, run.session_energy_kwh);
    const end = run.hours === null ? null : new Date(Date.parse(run.started_at) + run.hours * 3_600_000);
    const { place, automatic_session_id: id } = run;
    return html`
      ${end ? html`<small class=${dryingClass("readings")}>${span(run.started_at, end.toISOString())}</small>` : nothing}
      ${readings ? html`<small class=${dryingClass("readings")}>${readings}</small>` : nothing}
      <small class=${dryingClass("readings")}>Target: ${targetText(run)}</small>
      ${
        run.peak_temperature_celsius != null
          ? html`
        <small class=${dryingClass("readings")}>Session peak temperature: ${peakText(run.peak_temperature_celsius)}</small>`
          : nothing
      }
      ${
        canCorrect && place && id
          ? html`<button type="button" class=${dryingClass("correct", linkClass)}
        aria-label=${`Correct session, ${shortDay(run.started_at)}, ${place.name}`}
        @click=${() => this.open({ kind: "automatic", entry: { place, id } })}>Correct session</button>`
          : nothing
      }`;
  }

  private row(run: DryingRun, canCorrect: boolean) {
    const automatic = Boolean(run.automatic_session_id);
    const title = runTitle(run);
    return html`<li class=${dryingClass("history-row", automatic ? "automatic-run" : "")}>
      <span class=${dryingClass("history-copy")}>
        <strong>${title}</strong>
        <small>${runSource(run, this.narrow)}</small>
        ${automatic ? this.automatic(run, canCorrect) : nothing}
        ${run.notes ? html`<small>${run.notes}</small>` : nothing}
      </span>
      <span class=${dryingClass("value", "drying-value")}>${runValue(run)}</span>
      ${
        canCorrect && !this.narrow && !run.from_ams && !automatic
          ? html`
        <button type="button" class=${linkClass} aria-label=${`Edit drying of ${title}`}
          @click=${() => this.open({ kind: "edit", run })}>Edit</button>`
          : nothing
      }
    </li>`;
  }

  private dialog(spool: Spool) {
    const view = this.view;
    if (!view) return nothing;
    switch (view.kind) {
      case "record":
        return html`<filament-record-drying
        .dryer=${spool.place?.kind === "dryer" ? spool.place.code : null}
        .spools=${[{ code: spool.code, color: spool.color, filament: spool.filament }]}
        .onClose=${this.close}></filament-record-drying>`;
      case "edit":
        return html`<filament-edit-drying .run=${view.run} .onClose=${this.close}></filament-edit-drying>`;
      case "automatic":
        return html`<filament-review-session .code=${view.entry.place.code} .name=${view.entry.place.name}
        .sessionId=${view.entry.id} .onClose=${this.close}></filament-review-session>`;
      default: {
        const unreachable: never = view;
        return unreachable;
      }
    }
  }

  protected override render() {
    const { value, error } = readValue(this.spool.value);
    if (!value) return nothing;
    const archived = value.archived_at !== null;
    if (archived && !value.drying.length) return nothing;
    const member = this.session !== null && this.session.access.role !== "guest";
    const read = this.spool.value;
    const canCorrect = member && !error && !(read?.status === "ready" && read.refreshing);
    return html`<section class=${dryingClass("history", "spool-panel spool-list spool-drying")} aria-labelledby=${this.titleId}>
      <header class=${dryingClass("history-head")}><h2 class=${dryingClass("history-title")} id=${this.titleId}>Drying</h2>
        ${
          !archived && member
            ? html`<button type="button" class=${linkClass}
          @click=${() => this.open({ kind: "record" })}>${this.narrow ? "Record" : "Record drying"}</button>`
            : nothing
        }
      </header>
      ${error ? banner("The drying history could not be read. Shown runs may be out of date.", "unread_history") : nothing}
      ${
        value.drying.length
          ? html`<ul class=${dryingClass("history-list")}>
        ${repeat(
          value.drying,
          (run) => run.id,
          (run) => this.row(run, canCorrect),
        )}
      </ul>`
          : nothing
      }
    </section>${member ? this.dialog(value) : nothing}`;
  }
}

if (!customElements.get("filament-drying-history")) customElements.define("filament-drying-history", DryingHistory);

declare global {
  interface HTMLElementTagNameMap {
    "filament-drying-history": DryingHistory;
  }
}
