import { html, nothing, type PropertyValues } from "lit";
import type { Session, Visit } from "../data/automatic-drying";
import { dayAndTime, measured, span } from "../data/drying";
import { changeBoundary, correction, type Draft, problemText, type TimeProblem } from "../data/session-times";
import { banner } from "../ui";
import { automaticClass, confirmRemoval, DryerEditor, fact, planFacts, sessionActionsClass } from "./automatic-ui";
import { dryingDialog } from "./dialog";
import "./participation";
import { dryingClass, formClass, linkClass, primaryClass, secondaryClass } from "./styles";
import { sessionTime } from "./timing";

type Step = "review" | "edit" | "discard";
type Review = { session: Session; draft: Draft; step: Step; previous: Exclude<Step, "discard"> };

function detected(session: Session) {
  const start = session.detected_start ?? session.started_at;
  const period = session.detected_end ? span(start, session.detected_end) : `${dayAndTime(start)} · finish unknown`;
  return fact("Detected", html`${period}<span>${measured(session.peak_watts, session.energy_kwh)}</span>`);
}

class ReviewSession extends DryerEditor {
  static override properties = { snapshot: { attribute: false }, sessionId: { type: String } };

  declare snapshot: Session | undefined;
  declare sessionId: string | undefined;
  private review: Review | null = null;
  private invalid: TimeProblem | null = null;

  protected override willUpdate(changed: PropertyValues<this>) {
    super.willUpdate(changed);
    if (changed.has("sessionId") || changed.has("snapshot") || changed.has("code")) this.review = null;
    // In history open the whole session, not the visit of just one spool.
    const initial =
      this.snapshot ??
      this.dryer.value?.sessions.find((session) => session.id === this.sessionId && session.status === "recorded");
    if (initial && !this.review) {
      const step = initial.status === "recorded" ? "edit" : "review";
      this.review = { session: initial, draft: initial, step, previous: step };
    }
  }

  private boundary(review: Review, key: "started_at" | "ended_at", value: string) {
    review.draft = changeBoundary(review.draft, key, value);
    this.requestUpdate();
  }

  private step(review: Review, step: Step) {
    if (review.step !== "discard") review.previous = review.step;
    review.step = step;
    this.invalid = null;
    this.requestUpdate();
  }

  private submit(review: Review) {
    const result = correction(review.draft);
    if (typeof result === "string") this.invalid = result;
    else {
      this.invalid = null;
      this.save({ session: review.session, correction: result });
    }
    this.requestUpdate();
  }

  private readOnly(review: Review) {
    const { session, draft } = review;
    return html`
      ${fact("Started", `${dayAndTime(session.started_at)} · ${session.target_seconds ? "Assisted" : "detected from power"}`)}
      ${
        session.ended_at
          ? html`
        ${fact("Finished", dayAndTime(session.ended_at))}
        ${fact("Measured", measured(session.peak_watts, session.energy_kwh) ?? "")}
        <p>No spool was assigned. Add the spools that were inside, or discard the session if the dryer ran empty.</p>`
          : html`
          ${fact("Last reading", dayAndTime(session.last_reading ?? session.started_at))}
          <div class=${formClass}>${sessionTime("Finished", draft.ended_at, (value) => this.boundary(review, "ended_at", value))}</div>
          ${fact("Spools", draft.spools.map(({ code }) => code).join(", ") || "None assigned")}
          <p>Power readings became unavailable. Enter when the dryer stopped, or discard the session.
            A new session is detected only after the dryer is confirmed at standby.</p>
          <button type="button" class=${linkClass} @click=${() => this.step(review, "edit")}>Edit times and spools</button>`
      }`;
  }

  private editor(review: Review) {
    const { draft, session } = review;
    return html`<div class=${`${formClass} session-times`}>
      ${sessionTime("Started", draft.started_at, (value) => this.boundary(review, "started_at", value))}
      ${sessionTime("Finished", draft.ended_at, (value) => this.boundary(review, "ended_at", value))}
    </div>
    <filament-participation class=${dryingClass("participation")} .name=${this.name} .draft=${draft} .disabled=${this.change.busy}
      .onUpdate=${(spools: Visit[]) => {
        review.draft = { ...review.draft, spools };
        this.requestUpdate();
      }}>
    </filament-participation>
    <p>Each spool keeps only its own time in the dryer. The original measurements stay in history.</p>
    ${session.target_seconds ? planFacts(session) : detected(session)}`;
  }

  private unopened() {
    const { value, error } = this.dryer;
    return dryingDialog(this, {
      title: "Correct session",
      detail: this.name,
      onClose: this.close,
      className: automaticClass,
      body: html`${
        error
          ? banner(
              html`This session could not be read.
        <button type="button" class=${linkClass} @click=${this.retry}>Try again</button>`,
              "unread_session",
            )
          : html`<p>${value ? "This session is no longer available." : "Loading…"}</p>`
      }
      <button type="button" class=${secondaryClass} @click=${this.close}>Close</button>`,
    });
  }

  private actions(review: Review, blocked: boolean) {
    const editing = review.step === "edit";
    const canSave = editing || review.session.reason === "interrupted";
    return html`<div class=${sessionActionsClass}>
      <button type="button" class=${secondaryClass} ?disabled=${this.change.busy} @click=${this.close}>
        ${editing ? "Cancel" : "Decide later"}
      </button>
      ${
        canSave
          ? html`<button type="button" class=${primaryClass} ?disabled=${blocked} @click=${() => this.submit(review)}>
        ${editing ? "Save changes" : "Save session"}</button>`
          : html`<button type="button" class=${primaryClass} @click=${() => this.step(review, "edit")}>Add spools</button>`
      }
    </div>
    <button type="button" class=${linkClass} ?disabled=${blocked} @click=${() => this.step(review, "discard")}>Discard session</button>`;
  }

  protected override render() {
    if (this.runtime.session?.access.role === "guest") return nothing;
    const review = this.review;
    if (!review) return this.unopened();
    const { session, step } = review;
    const failed = Boolean(this.dryer.error);
    if (step === "discard")
      return confirmRemoval(this, {
        action: "Discard session",
        detail: `${this.name} · ${dayAndTime(session.started_at)}`,
        change: this.change,
        close: this.close,
        failed,
        cancel: () => this.step(review, review.previous),
        confirm: () => this.save({ session, correction: null }),
        text: "This removes the session and its entries from spool history. It does not move spools or operate the dryer.",
      });
    const notice = failed
      ? banner("Session details may be out of date. Close and reopen to try again.", "out_of_date")
      : this.invalid
        ? banner(problemText(this.invalid), this.invalid)
        : this.change.notice();
    return dryingDialog(this, {
      title: step === "edit" ? "Correct session" : "Review drying session",
      detail: `${this.name} · ${session.target_seconds ? "Assisted" : "Detected automatically"}`,
      className: automaticClass,
      onClose: this.close,
      body: html`${step === "edit" ? this.editor(review) : this.readOnly(review)}
        ${notice}${this.actions(review, failed || !this.dryer.value || this.change.blocked)}`,
    });
  }
}

if (!customElements.get("filament-review-session")) customElements.define("filament-review-session", ReviewSession);
