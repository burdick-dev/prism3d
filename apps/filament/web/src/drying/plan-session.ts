import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { type Choice, choices } from "../data/assignment";
import { guidance, validHours, validTemperature } from "../data/assisted";
import type { Session } from "../data/automatic-drying";
import { dayAndTime } from "../data/drying";
import type { Places } from "../data/places";
import { readValue } from "../data/query";
import { banner } from "../ui";
import { automaticClass, DryerEditor, fact, sessionActionsClass, sessionFactClass } from "./automatic-ui";
import { dryingDialog } from "./dialog";
import { choiceLabel } from "./spool-search";
import { placesResource } from "./stock";
import { dryingClass, fieldClass, formClass, inputClass, linkClass, primaryClass, secondaryClass } from "./styles";

type PlanStep = "spools" | "targets";

class PlanSession extends DryerEditor {
  static override properties = { detected: { attribute: false } };

  declare detected: Session | undefined;
  private readonly places = new ResourceController<Places>(this);
  private selected: readonly string[] = [];
  private step: PlanStep = "spools";
  private picking = false;
  private invalid = { temperature: false, hours: false };

  protected override firstUpdated() {
    this.places.use(this.runtime, placesResource);
  }

  private selection() {
    const { value, error } = readValue(this.places.value);
    const picked = value ? choices(value, null, "").filter(({ chip }) => this.selected.includes(chip.code)) : [];
    const active = this.dryer.value?.sessions.find((session) => session.status === "active");
    const runChanged = this.detected?.id !== active?.id || Boolean(active?.target_seconds);
    const unavailable = Boolean(this.dryer.error || error) || runChanged || picked.length !== this.selected.length;
    return { picked, unavailable, pending: !value || !this.dryer.value };
  }

  private move(step: PlanStep) {
    this.step = step;
    this.invalid = { temperature: false, hours: false };
    this.requestUpdate();
  }

  private pick(choice: Choice) {
    this.selected = [...this.selected, choice.chip.code];
    this.picking = false;
    this.requestUpdate();
  }

  private spools({ picked, unavailable, pending }: ReturnType<PlanSession["selection"]>) {
    return html`<p>Choosing a spool does not move it. Its place in inventory stays as it is.</p>
      ${repeat(
        picked,
        ({ chip }) => chip.code,
        (item) => html`
        <div class=${sessionFactClass}><strong>${choiceLabel(item)}</strong>${item.from}
          <button type="button" class=${linkClass} aria-label=${`Remove ${choiceLabel(item)}`} @click=${() => {
            this.selected = this.selected.filter((code) => code !== item.chip.code);
            this.requestUpdate();
          }}>Remove</button>
        </div>`,
      )}
      <div class=${sessionActionsClass}>
        <button type="button" class=${secondaryClass} @click=${this.close}>Cancel</button>
        <button type="button" class=${secondaryClass} ?disabled=${unavailable || pending}
          @click=${() => {
            this.picking = true;
            this.requestUpdate();
          }}>Add a spool</button>
        <button type="button" class=${primaryClass} ?disabled=${unavailable || pending || !picked.length}
          @click=${() => this.move("targets")}>Continue</button>
      </div>`;
  }

  private submit(event: SubmitEvent) {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    const data = new FormData(event.currentTarget);
    const temperature = Number(data.get("temperature"));
    const hours = Number(String(data.get("hours")).replace(",", "."));
    this.invalid = { temperature: !validTemperature(temperature), hours: !validHours(hours) };
    this.requestUpdate();
    const { picked, unavailable, pending } = this.selection();
    if (this.invalid.temperature || this.invalid.hours || unavailable || pending || !picked.length) return;
    this.save({
      plan: {
        spools: picked.map(({ chip }) => chip.code),
        target_temperature_celsius: temperature,
        target_hours: hours,
        detected_id: this.detected?.id,
      },
    });
  }

  private targets({ picked, unavailable }: ReturnType<PlanSession["selection"]>) {
    const { suggestion, missing, values } = guidance(picked);
    return html`
      ${this.detected ? fact("Detected run", `The plan is added to the run already being recorded. It stays one session, starting at ${dayAndTime(this.detected.started_at)}.`) : nothing}
      ${fact(
        "Material guidance",
        picked.map((item, index) => {
          const dry = values[index];
          return html`<span>${choiceLabel(item)} · ${dry ? `${dry.temperature} °C for ${dry.hours} h` : "No complete drying guidance"}</span>`;
        }),
      )}
      ${
        suggestion
          ? html`<p>Suggested from the material guidance for these spools. Change either value if you need to.</p>`
          : banner(
              missing
                ? "Drying guidance is incomplete. No values are suggested. Enter targets yourself."
                : "These spools have different drying guidance, so no values are suggested. A setting that suits one may harm another. Enter targets yourself, or dry them separately.",
              missing ? "guidance_incomplete" : "guidance_differs",
            )
      }
      <form class=${formClass} @submit=${(event: SubmitEvent) => this.submit(event)} novalidate>
        ${this.targetFields(suggestion)}
        <p>Set and start the dryer yourself. Filament only records the session.</p>
        <div class=${sessionActionsClass}>
          <button type="button" class=${secondaryClass} ?disabled=${this.change.busy} @click=${() => this.move("spools")}>Back</button>
          <button type="submit" class=${primaryClass} ?disabled=${this.change.blocked || unavailable}>
            ${this.detected ? "Add plan to this run" : "Start session"}
          </button>
        </div>
      </form>`;
  }

  private targetFields(suggestion: ReturnType<typeof guidance>["suggestion"]) {
    return html`
      <label class=${dryingClass("session-label", fieldClass)}>Target temperature (°C)<input class=${dryingClass("session-input", inputClass)} name="temperature" inputmode="numeric" placeholder="1 to 150"
        .defaultValue=${String(suggestion?.temperature ?? "")} aria-invalid=${this.invalid.temperature}></label>
      ${this.invalid.temperature ? banner("Enter a temperature from 1 to 150 °C.", "target_temperature") : nothing}
      <label class=${dryingClass("session-label", fieldClass)}>Target duration (hours)<input class=${dryingClass("session-input", inputClass)} name="hours" inputmode="decimal" placeholder="Up to 168, for example 4.5"
        .defaultValue=${String(suggestion?.hours ?? "")} aria-invalid=${this.invalid.hours}></label>
      ${this.invalid.hours ? banner("Enter hours above 0, up to 168. Decimals are allowed, for example 4.5.", "target_duration") : nothing}`;
  }

  protected override render() {
    if (this.runtime.session?.access.role === "guest") return nothing;
    const state = this.selection();
    return html`${dryingDialog(this, {
      title: "Plan a drying session",
      detail: this.name,
      className: automaticClass,
      onClose: this.close,
      body: html`
        ${state.unavailable && !state.pending ? banner("Stock or session details changed. Close and reopen to check them.", "out_of_date") : nothing}
        ${this.step === "targets" ? this.targets(state) : this.spools(state)}
        ${this.change.notice()}`,
    })}
    ${
      this.picking
        ? html`<filament-drying-spool-search .detail=${"Choose a spool to dry. This will not move it."}
      .exclude=${this.selected} .onChoose=${this.pick.bind(this)}
      .onClose=${() => {
        this.picking = false;
        this.requestUpdate();
      }}>
    </filament-drying-spool-search>`
        : nothing
    }`;
  }
}

if (!customElements.get("filament-plan-session")) customElements.define("filament-plan-session", PlanSession);
