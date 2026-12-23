import { html, nothing, type PropertyValues } from "lit";
import { type DryingRun, localInput, runEnd, runSpools, runTitle } from "../data/drying";
import { banner } from "../ui";
import { dryingDialog } from "./dialog";
import { DryingEditor } from "./editor";
import { editMutation } from "./stock";
import { actionsClass, formClass, noteClass, primaryClass, secondaryClass } from "./styles";
import { readTiming, timingFields } from "./timing";

class EditDrying extends DryingEditor {
  static override properties = { run: { attribute: false } };

  declare run: DryingRun | undefined;
  private temperature = "";
  private hours = "";
  private started: string | null = null;
  private error: string | null = null;

  protected override willUpdate(changed: PropertyValues<this>) {
    super.willUpdate(changed);
    if (changed.has("run")) {
      this.temperature = this.run?.temperature_celsius == null ? "" : String(this.run.temperature_celsius);
      this.hours = String(this.run?.hours ?? "");
      this.started = null;
      this.error = null;
      this.change.reset();
    }
  }

  private timing(run: DryingRun) {
    const parsed = readTiming(this.temperature, this.hours, this.started ?? run.started_at);
    if (parsed.ok && this.started === null) parsed.value.started_at = run.started_at;
    return parsed;
  }

  private submit(event: SubmitEvent, run: DryingRun) {
    event.preventDefault();
    const timing = this.timing(run);
    this.error = timing.ok ? null : timing.error;
    this.requestUpdate();
    if (timing.ok)
      void this.change.run(
        this.runtime,
        editMutation,
        {
          id: run.id,
          timing: timing.value,
          spools: run.spools,
        },
        this.close,
      );
  }

  private fields(run: DryingRun) {
    return timingFields({
      temperature: this.temperature,
      hours: this.hours,
      started: this.started ?? localInput(run.started_at),
      setTemperature: (value) => {
        this.temperature = value;
        this.requestUpdate();
      },
      setHours: (value) => {
        this.hours = value;
        this.requestUpdate();
      },
      setStarted: (value) => {
        this.started = value;
        this.requestUpdate();
      },
    });
  }

  protected override render() {
    const run = this.run;
    if (!run || run.from_ams || run.automatic_session_id) return nothing;
    const timing = this.timing(run);
    return dryingDialog(this, {
      title: "Edit drying",
      detail: `${runTitle(run)} · ${runSpools(run)}`,
      className: "edit-drying",
      onClose: this.close,
      body: html`<form class=${formClass} @submit=${(event: SubmitEvent) => this.submit(event, run)} novalidate>
        ${this.fields(run)}
        ${timing.ok ? html`<p class=${noteClass}>Ended ${runEnd(timing.value.started_at, timing.value.hours)}.</p>` : nothing}
        ${this.error ? banner(this.error, "invalid_timing") : this.change.notice()}
        <div class=${actionsClass}>
          <button type="button" class=${secondaryClass} ?disabled=${this.change.busy} @click=${this.close}>Cancel</button>
          <button type="submit" class=${primaryClass} ?disabled=${this.change.busy}>${this.change.busy ? "Saving…" : "Save"}</button>
        </div>
      </form>`,
    });
  }
}

if (!customElements.get("filament-edit-drying")) customElements.define("filament-edit-drying", EditDrying);

declare global {
  interface HTMLElementTagNameMap {
    "filament-edit-drying": EditDrying;
  }
}
