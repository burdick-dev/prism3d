import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import { progress, targetText } from "../data/assisted";
import type { Session } from "../data/automatic-drying";
import { clock, dayAndTime, elapsed, energyText, span } from "../data/drying";
import type { Places } from "../data/places";
import { readValue } from "../data/query";
import { listedText } from "../data/spool-names";
import { banner } from "../ui";
import {
  automaticClass,
  DryerEditor,
  fact,
  planFacts,
  power,
  reason,
  sessionActionsClass,
  sessionFactClass,
  sessionLabelClass,
} from "./automatic-ui";
import { dryingDialog } from "./dialog";
import { LiveClock } from "./live-clock";
import { placesResource } from "./stock";
import { formClass, primaryClass, secondaryClass } from "./styles";
import { sessionTime } from "./timing";

function assistedProgress(session: Session) {
  const { actual, remaining } = progress(session);
  if (session.ended_at)
    return fact(
      "Actual duration",
      html`${actual}
    ${session.detected_end ? html`<span>Power stayed at standby from ${dayAndTime(session.detected_end)}. Recorded once.</span>` : nothing}`,
    );
  return html`${fact("Elapsed", actual)}
    ${
      remaining > 0
        ? fact("Remaining", elapsed(remaining))
        : html`
      <div class=${sessionFactClass} role="status">
        <small class=${sessionLabelClass}>Target duration reached</small>
        ${remaining < 0 ? `${elapsed(-remaining)} past the target duration. ` : ""}
        This is a reminder only. The dryer may still be running.
      </div>`
    }
    ${session.power_interrupted ? banner("Power readings became unavailable. Missing readings are not zero. The timer continues. Finish the session when you stop the dryer.", "power_interrupted") : nothing}`;
}

class SessionDetails extends DryerEditor {
  static override properties = { sessionId: { type: String }, onCorrect: { attribute: false } };

  declare sessionId: string;
  declare onCorrect: (session: Session) => void;
  private readonly places = new ResourceController<Places>(this);
  private readonly clock = new LiveClock(this);
  private finishing: { session: Session; value: string } | null = null;
  private invalid = false;

  protected override firstUpdated() {
    this.places.use(this.runtime, placesResource);
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    super.willUpdate(changed);
    const current = this.current;
    if (changed.has("sessionId") || current?.status !== "active" || this.guest) this.finishing = null;
    this.clock.use(current?.status === "active");
  }

  private get current() {
    return this.dryer.value?.sessions.find((session) => session.id === this.sessionId);
  }

  private get guest() {
    return this.runtime.session?.access.role === "guest";
  }

  private setFinished(value: string) {
    if (this.finishing) this.finishing.value = value;
    this.requestUpdate();
  }

  private finish() {
    if (!this.finishing || this.current?.status !== "active") return;
    const { session, value } = this.finishing;
    const ended = Date.parse(value);
    this.invalid = !(ended > Date.parse(session.started_at) && ended <= Date.now());
    if (!this.invalid) this.save({ finish: session, finished_at: value });
    this.requestUpdate();
  }

  private finishDialog({ session, value }: NonNullable<SessionDetails["finishing"]>) {
    const seconds = (Date.parse(value) - Date.parse(session.started_at)) / 1000;
    return dryingDialog(this, {
      title: "Finish this session?",
      detail: this.name,
      className: automaticClass,
      onClose: this.close,
      body: html`<div class=${formClass}>${sessionTime("Finished", value, (next) => this.setFinished(next))}</div>
        ${fact("Actual duration", seconds > 0 ? elapsed(seconds) : "—")}
        <p>Target: ${targetText(session)}. Finishing early or late changes the actual duration, not the plan.
          Nothing is sent to the dryer.</p>
        ${this.invalid ? banner("Choose a finish after the start and not in the future.", "finish") : this.change.notice()}
        <div class=${sessionActionsClass}>
          <button type="button" class=${secondaryClass} ?disabled=${this.change.busy} @click=${() => {
            this.finishing = null;
            this.requestUpdate();
          }}>Cancel</button>
          <button type="button" class=${primaryClass} ?disabled=${Boolean(this.dryer.error) || this.change.blocked}
            @click=${() => this.finish()}>Finish session</button>
        </div>`,
    });
  }

  private assisted(session: Session) {
    const active = session.status === "active";
    const click = () => {
      if (!active) return this.onCorrect(session);
      this.finishing = { session, value: new Date().toISOString() };
      this.invalid = false;
      this.change.reset();
      this.requestUpdate();
    };
    return html`${fact("Started", dayAndTime(session.started_at))}
      ${assistedProgress(session)}${planFacts(session)}
      ${fact("Spools", session.spools.map(({ code }) => code).join(", "))}
      <p>${this.guest ? "View only. " : ""}Filament does not control the dryer.</p>
      <div class=${sessionActionsClass}>
        <button type="button" class=${secondaryClass} @click=${this.close}>Close</button>
        ${
          !this.guest
            ? html`<button type="button" class=${primaryClass} ?disabled=${Boolean(this.dryer.error)}
          @click=${click}>${active ? "Finish session" : "Correct session"}</button>`
            : nothing
        }
      </div>`;
  }

  private spools(session: Session) {
    const { value } = readValue(this.places.value);
    const spools = value?.places.find(({ code }) => code === this.code)?.spools;
    return fact(
      "Spools",
      session.spools.length
        ? session.spools.map(
            (visit) => html`
      <span>${listedText(spools?.find(({ code }) => code === visit.code)?.color?.name, visit.code)} ·
        ${visit.ended_at ? span(visit.started_at, visit.ended_at) : `since ${clock(visit.started_at)}`}</span>`,
          )
        : "None assigned",
    );
  }

  private detected(session: Session) {
    const active = session.status === "active";
    return html`
      ${fact("Started", `${dayAndTime(session.started_at)} · detected from power`)}
      ${session.reason ? fact(reason(session), `Last reading · ${dayAndTime(session.last_reading ?? session.started_at)}`) : nothing}
      ${session.ended_at ? fact("Finished", dayAndTime(session.ended_at)) : nothing}
      ${session.reason !== "interrupted" ? fact("Elapsed", progress(session).actual) : nothing}
      ${active ? fact("Power now", power(session)) : nothing}
      ${fact("Peak", session.peak_watts === null ? "Unavailable" : `${session.peak_watts} W`)}
      ${session.energy_kwh !== null ? fact(active ? "Energy so far" : "Energy", energyText(session.energy_kwh)) : nothing}
      ${this.spools(session)}
      <p>Filament does not control the dryer. Temperature and dryness are never inferred from power.</p>`;
  }

  protected override render() {
    const session = this.current;
    if (this.finishing) return this.finishDialog(this.finishing);
    const assisted = Boolean(session?.target_seconds);
    const detail = assisted
      ? `${this.name} · Assisted`
      : session?.status === "active"
        ? `${this.name} · In progress`
        : this.name;
    return dryingDialog(this, {
      title: "Drying session",
      detail,
      className: automaticClass,
      onClose: this.close,
      body:
        session && assisted
          ? this.assisted(session)
          : html`
        ${session ? this.detected(session) : html`<p>This session is no longer available.</p>`}
        <button type="button" class=${secondaryClass} @click=${this.close}>Close</button>`,
    });
  }
}

if (!customElements.get("filament-session-details")) customElements.define("filament-session-details", SessionDetails);
