import { html, nothing } from "lit";
import type { Result } from "../../project-files/snapshots-api";
import { banner } from "./ui";

type Failure = Extract<Result<never>, { kind: "rejected" | "unconfirmed" }>;

/** An uncertain write retains its submitted body for replay, even if the panel collapses. */
export class SnapshotAttempt<Body, Outcome> {
  private attempt: { body: Body; failure?: Failure } | undefined;
  private reloading = false;

  constructor(private readonly changed: () => void) {}

  get pinned() {
    return !!this.attempt && this.attempt.failure?.kind !== "rejected";
  }

  get stale() {
    return this.attempt?.failure?.kind === "rejected" && this.attempt.failure.status === 409;
  }

  get blocked() {
    return this.stale || (!!this.attempt && !this.attempt.failure);
  }

  get retrying() {
    return this.attempt?.failure?.kind === "unconfirmed";
  }

  async submit(body: Body, write: (body: Body) => Promise<Result<Outcome>>) {
    if (this.blocked) return;
    const attempt = { body: this.pinned && this.attempt ? this.attempt.body : body };
    this.attempt = attempt;
    this.changed();
    const result = await write(attempt.body).catch((): Failure => ({ kind: "unconfirmed" }));
    if (this.attempt !== attempt) return;
    if (result.kind === "saved") this.attempt = undefined;
    else this.attempt = { ...attempt, failure: result };
    this.changed();
    return result.kind === "saved" ? result.result : undefined;
  }

  feedback(label: string, reload: () => Promise<boolean>) {
    const attempt = this.attempt;
    if (!attempt) return nothing;
    const error = attempt.failure;
    if (!error) return html`<p role="status">Saving…</p>`;
    const code = error.kind === "rejected" ? `rejected_${error.status}` : "unconfirmed";
    return html`${banner(code, message(error))}
      ${
        this.stale
          ? html`<button type="button" class="project-chip" ?disabled=${this.reloading}
        @click=${() => void this.reload(reload)}>${label}</button>`
          : nothing
      }`;
  }

  private async reload(reload: () => Promise<boolean>) {
    if (this.reloading) return;
    this.reloading = true;
    this.changed();
    if (await reload().catch(() => false)) this.attempt = undefined;
    this.reloading = false;
    this.changed();
  }
}

function message(failure: Failure) {
  if (failure.kind === "unconfirmed") return "Could not confirm the result. Retry this same request.";
  if (failure.status === 404) return "This project or snapshot is unavailable.";
  if (failure.status === 409)
    return "The project changed or this request conflicts with an earlier save. Reload and check before submitting again.";
  return "Check your entries and try again.";
}
