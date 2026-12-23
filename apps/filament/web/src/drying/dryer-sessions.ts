import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { progress } from "../data/assisted";
import { type Dryer, dryerResource, type Session } from "../data/automatic-drying";
import { clock, dayAndTime, elapsed, shortDay, span } from "../data/drying";
import { readValue } from "../data/query";
import { banner } from "../ui";
import { automaticClass, power, reason, sessionFactClass, sessionLabelClass } from "./automatic-ui";
import { dryingDialog } from "./dialog";
import { DryingElement } from "./editor";
import { LiveClock } from "./live-clock";
import "./plan-session";
import "./review-session";
import "./session-details";
import { dryingClass, linkClass, secondaryClass } from "./styles";

type View =
  | { kind: "pending" }
  | { kind: "plan"; detected: Session | undefined }
  | { kind: "details"; id: string }
  | { kind: "review"; snapshot: Session };

function activeSummary(session: Session) {
  const { actual, remaining } = progress(session);
  if (!session.target_seconds)
    return `Drying now · detected ${clock(session.started_at)} · ${actual} · ${power(session)}`;
  if (remaining > 0)
    return `Drying now · ${actual} elapsed · ${elapsed(remaining)} remaining · target ${session.target_temperature_celsius} °C`;
  return `Target duration reached · ${actual} · still in progress. The dryer may still be running.`;
}

class DryerSessions extends DryingElement {
  static override properties = { code: { type: String }, name: { type: String } };

  declare code: string;
  declare name: string;
  private readonly read = new ResourceController<Dryer>(this);
  private readonly clock = new LiveClock(this);
  private view: View | null = null;
  private session: typeof this.runtime.session = null;

  protected override willUpdate(changed: PropertyValues<this>) {
    if (changed.has("code")) this.read.use(this.runtime, this.code ? dryerResource(this.code) : undefined);
    if (changed.has("code") || this.session !== this.runtime.session) this.view = null;
    this.session = this.runtime.session;
    this.clock.use(this.sessions.some((session) => session.status === "active"));
  }

  private get sessions() {
    return readValue(this.read.value).value?.sessions ?? [];
  }

  private get guest() {
    return this.runtime.session?.access.role === "guest";
  }

  private open(view: View | null) {
    this.view = view;
    this.requestUpdate();
  }

  private readonly close = () => this.open(null);

  private choose(session: Session) {
    this.open(
      this.guest || session.status === "active"
        ? { kind: "details", id: session.id }
        : { kind: "review", snapshot: session },
    );
  }

  private pending(sessions: readonly Session[]) {
    return dryingDialog(this, {
      title: "Sessions to review",
      detail: `${this.name} · ${sessions.length} sessions`,
      className: automaticClass,
      onClose: this.close,
      body: html`${repeat(
        sessions,
        ({ id }) => id,
        (session) => html`
        <button type="button" class=${sessionFactClass} @click=${() => this.choose(session)}>
          <small class=${sessionLabelClass}>${reason(session)}</small>
          ${
            session.ended_at
              ? `${shortDay(session.started_at)} · ${span(session.started_at, session.ended_at)} · ${progress(session).actual}`
              : `${dayAndTime(session.started_at)} · readings unavailable since ${dayAndTime(session.last_reading ?? session.started_at)}`
          } ›
        </button>`,
      )}
        <p>Each session is reviewed on its own. A session stays here until it is saved or discarded.</p>
        <button type="button" class=${secondaryClass} @click=${this.close}>Close</button>`,
    });
  }

  private dialog(pending: readonly Session[]) {
    const view = this.view;
    if (!view) return nothing;
    switch (view.kind) {
      case "pending":
        return this.pending(pending);
      case "plan":
        return html`<filament-plan-session .code=${this.code} .name=${this.name}
        .detected=${view.detected} .onClose=${this.close}></filament-plan-session>`;
      case "details":
        return html`<filament-session-details .code=${this.code} .name=${this.name}
        .sessionId=${view.id} .onClose=${this.close}
        .onCorrect=${(session: Session) => this.choose(session)}></filament-session-details>`;
      case "review":
        return html`<filament-review-session .code=${this.code} .name=${this.name}
        .snapshot=${view.snapshot} .onClose=${this.close}></filament-review-session>`;
      default: {
        const unreachable: never = view;
        return unreachable;
      }
    }
  }

  private active(session: Session | undefined, failed: boolean) {
    return html`<div class=${dryingClass("session-row", "dryer-current")}>
      ${
        session
          ? html`<span class=${dryingClass("current", "drying-current")}>${activeSummary(session)}</span>
        <button type="button" class=${linkClass} @click=${() => this.choose(session)}>View session</button>
        <p class=${dryingClass("dryer-note")}>Filament does not control the dryer.</p>`
          : nothing
      }
      ${
        !this.guest && !session?.target_seconds
          ? html`<button type="button" class=${secondaryClass}
        ?disabled=${failed} @click=${() => this.open({ kind: "plan", detected: session })}>
        ${session ? "Add a plan" : "Plan a session"}</button>`
          : nothing
      }
    </div>`;
  }

  private rows(pending: readonly Session[], latest: Session | undefined, failed: boolean) {
    const only = pending.length === 1 ? pending[0] : undefined;
    return html`
      ${
        pending.length
          ? html`<div class=${dryingClass("session-row")}>
        <span class=${dryingClass("summary")}>${only ? `1 session needs review · ${reason(only).toLowerCase()}` : `${pending.length} sessions need review`}</span>
        <button type="button" class=${linkClass} ?disabled=${failed}
          @click=${() => (only ? this.choose(only) : this.open({ kind: "pending" }))}>${this.guest ? "View details" : "Review"}</button>
      </div>`
          : nothing
      }
      ${
        latest
          ? html`<div class=${dryingClass("session-row")}><span class=${dryingClass("summary")}>Last run ${shortDay(latest.started_at)} · ${progress(latest).actual} ·
        ${latest.corrected ? "times corrected" : latest.target_seconds ? "assisted" : "detected"}</span>
        <button type="button" class=${linkClass} ?disabled=${failed} @click=${() => this.choose(latest)}>
          ${this.guest ? "View last run" : "Correct session"}</button></div>`
          : nothing
      }`;
  }

  protected override render() {
    const { value, error } = readValue(this.read.value);
    if (!value && !error) return nothing;
    const active = this.sessions.find((session) => session.status === "active");
    const pending = this.sessions.filter((session) => session.status === "review");
    const latest = this.sessions.find((session) => session.status === "recorded");
    if (this.guest && !active && !pending.length && !latest && !error) return nothing;
    return html`<section class=${dryingClass("sessions", "dryer-sessions")} aria-label="Drying sessions">
      ${
        error
          ? banner(
              html`Drying sessions could not be read. Shown details may be out of date.
        <button type="button" class=${linkClass} @click=${() => this.read.retry()}>Try again</button>`,
              "unread_session",
            )
          : nothing
      }
      ${this.active(active, Boolean(error))}
      ${this.rows(pending, latest, Boolean(error))}
    </section>${this.dialog(pending)}`;
  }
}

if (!customElements.get("filament-dryer-sessions")) customElements.define("filament-dryer-sessions", DryerSessions);

declare global {
  interface HTMLElementTagNameMap {
    "filament-dryer-sessions": DryerSessions;
  }
}
