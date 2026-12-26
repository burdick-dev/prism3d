import { html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { appHref } from "../app-path";
import type { Detection, Dryer } from "../data/automatic-drying";
import { banner, uniqueId } from "../ui";
import { automaticClass, confirmRemoval, DryerEditor, fact, sessionActionsClass } from "./automatic-ui";
import { dryingDialog } from "./dialog";
import { dryingClass, fieldClass, formClass, inputClass, linkClass, primaryClass, secondaryClass } from "./styles";

const fields = [
  ["start_watts", "Start at or above (W)", 40],
  ["start_seconds", "Confirm start after (seconds)", 120],
  ["standby_watts", "Standby at or below (W)", 5],
  ["stop_seconds", "Confirm finish after (seconds)", 900],
] as const;
type Errors = Partial<Record<keyof Detection, string>>;

function checked(form: FormData) {
  const parse = (key: keyof Detection) => {
    const text = String(form.get(key)).trim().replace(",", ".");
    return /^\d+(\.\d+)?$/.test(text) ? Number(text) : Number.NaN;
  };
  const start_watts = parse("start_watts");
  const standby_watts = parse("standby_watts");
  const start_seconds = parse("start_seconds");
  const stop_seconds = parse("stop_seconds");
  const errors: Errors = {};
  if (!(start_watts > 0 && start_watts <= 100000)) errors.start_watts = "Enter more than 0 and at most 100000 W.";
  if (!(standby_watts >= 0 && standby_watts < 100000))
    errors.standby_watts = "Enter at least 0 and less than 100000 W.";
  else if (standby_watts >= start_watts) errors.standby_watts = "Standby must be lower than start.";
  const valid = (value: number) => Number.isInteger(value) && value >= 1 && value <= 86400;
  if (!valid(start_seconds)) errors.start_seconds = "Enter whole seconds from 1 to 86400.";
  if (!valid(stop_seconds)) errors.stop_seconds = "Enter whole seconds from 1 to 86400.";
  return { errors, config: { start_watts, standby_watts, start_seconds, stop_seconds } };
}

class DetectionDialog extends DryerEditor {
  private step: "intro" | "enable" | "disable" = "intro";
  private errors: Errors = {};
  private readonly fieldsId = uniqueId("detection");

  private move(step: DetectionDialog["step"]) {
    this.step = step;
    this.requestUpdate();
  }

  private submit(event: SubmitEvent) {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    const { value } = this.dryer;
    if (!value || value.sessions.some((session) => session.status === "active")) return;
    const result = checked(new FormData(event.currentTarget));
    this.errors = result.errors;
    this.requestUpdate();
    if (!Object.keys(result.errors).length) this.save({ config: result.config });
  }

  private form(config: Detection | null) {
    return html`<form class=${formClass} @submit=${(event: SubmitEvent) => this.submit(event)} novalidate>
      ${repeat(
        fields,
        ([key]) => key,
        ([key, label, example]) => {
          const error = this.errors[key];
          const id = `${this.fieldsId}-${key}`;
          return html`<label class=${dryingClass("session-label", fieldClass)}><span>${label}</span><input class=${dryingClass("session-input", inputClass)} name=${key}
          inputmode=${key.endsWith("watts") ? "decimal" : "numeric"}
          .defaultValue=${String(config?.[key] ?? "")} placeholder=${`e.g. ${example}`}
          aria-invalid=${Boolean(error)} aria-describedby=${error ? id : nothing} ?disabled=${this.change.busy}></label>
          ${error ? banner(html`<span id=${id}>${error}</span>`, key) : nothing}`;
        },
      )}
      <p>Periods are whole seconds, from 1 to 86400. A spike shorter than the start period is ignored.
        A heater pause shorter than the finish period stays in the same session. Energy in kWh is recorded when the meter
        reports it; it is not a threshold.</p>
      <div class=${sessionActionsClass}>
        <button type="button" class=${secondaryClass} ?disabled=${this.change.busy} @click=${this.close}>Cancel</button>
        <button type="submit" class=${primaryClass} ?disabled=${this.change.blocked}>Save detection</button>
      </div>
    </form>`;
  }

  private setup(dryer: Dryer) {
    if (dryer.power_linked && (dryer.config || this.step === "enable")) return this.form(dryer.config);
    return html`<p>Filament records a session when this dryer draws sustained power. It only reads the meter.
      It never switches the dryer on or off.</p>
      ${
        dryer.power_linked
          ? fact("Meter", `${dryer.meter_name ?? "Linked meter"} · power in watts`)
          : html`<p>Link a power meter in <a class="link-chip" href=${appHref("/settings")}>Settings → General → Home Assistant</a>.</p>`
      }
      <div class=${sessionActionsClass}>
        <button type="button" class=${secondaryClass} @click=${this.close}>Close</button>
        ${
          dryer.power_linked
            ? html`<button type="button" class=${primaryClass} @click=${() => this.move("enable")}>Turn on detection</button>`
            : nothing
        }
      </div>`;
  }

  private readOnly(config: Detection | null, failed: boolean, active: boolean) {
    return html`
      ${failed ? banner("Settings may be out of date. Close and reopen to try again.", "out_of_date") : nothing}
      ${active ? banner("Detection settings cannot be changed or turned off until this session finishes.", "session_active") : nothing}
      ${config ? fields.map(([key, label]) => fact(label, config[key])) : nothing}
      <button type="button" class=${secondaryClass} @click=${this.close}>Close</button>`;
  }

  protected override render() {
    const { value, error } = this.dryer;
    if (!value && !error) return nothing;
    const active = value?.sessions.some((session) => session.status === "active") ?? false;
    const config = value?.config ?? null;
    const detail = [this.name, config ? "On" : "Off", active ? "recording a session" : value?.meter_name]
      .filter(Boolean)
      .join(" · ");
    if (value && config && this.step === "disable" && !active && !error) {
      return confirmRemoval(this, {
        action: "Turn off detection",
        detail,
        change: this.change,
        close: this.close,
        cancel: () => this.move("intro"),
        confirm: () => this.save({ config: null }),
        text: "Recorded sessions stay in history. This does not switch the dryer off.",
      });
    }
    return dryingDialog(this, {
      title: "Automatic detection",
      detail,
      className: automaticClass,
      onClose: this.close,
      body:
        !value || active || error
          ? this.readOnly(config, Boolean(error), active)
          : html`
        ${this.setup(value)}
        ${
          config
            ? html`<button type="button" class=${linkClass} ?disabled=${this.change.blocked}
          @click=${() => this.move("disable")}>Turn off detection</button>`
            : nothing
        }
        ${this.change.notice()}`,
    });
  }
}

if (!customElements.get("filament-detection-dialog"))
  customElements.define("filament-detection-dialog", DetectionDialog);
