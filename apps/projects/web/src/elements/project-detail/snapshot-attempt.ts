import type { BrowserRuntime, Session } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import type { Capture, Restore, Result, Summary } from "../../project-files/snapshots-api";
import { banner } from "./ui";

type Failure = Extract<Result<never>, { kind: "rejected" | "unconfirmed" }>;
type Attempt<Body> = { body: Body; failure?: Failure };
type Receipt<Body, Outcome> = { body: Body; result: Outcome };

class AttemptState<Body, Outcome> {
  attempt: Attempt<Body> | undefined;
  receipt: Receipt<Body, Outcome> | undefined;
  readonly listeners = new Set<() => void>();

  notify() {
    for (const listener of this.listeners) listener();
  }
}

// Preserve only submitted requests and restore receipts, not an unsubmitted editor
// or a server record. The verified session bounds the lifetime; nothing is persisted.
type Attempts<Body, Outcome> = WeakMap<
  BrowserRuntime,
  {
    session: Session;
    records: Map<string, AttemptState<Body, Outcome>>;
  }
>;

const captures: Attempts<Capture, Summary> = new WeakMap();
const restores: Attempts<Restore, string> = new WeakMap();

function stateFor<Body, Outcome>(index: Attempts<Body, Outcome>, runtime: BrowserRuntime, key: string) {
  const session = runtime.session;
  if (!session) {
    index.delete(runtime);
    return undefined;
  }
  let active = index.get(runtime);
  if (active?.session !== session) {
    active = { session, records: new Map() };
    index.set(runtime, active);
  }
  let state = active.records.get(key);
  if (!state) {
    state = new AttemptState();
    active.records.set(key, state);
  }
  return state;
}

export const captureState = (runtime: BrowserRuntime, project: string) => stateFor(captures, runtime, project);
export const restoreState = (runtime: BrowserRuntime, project: string, snapshot: string) =>
  stateFor(restores, runtime, JSON.stringify([project, snapshot]));

/** An uncertain write retains the submitted body for replay, even if the detail remounts. */
export class SnapshotAttempt<Body, Outcome> {
  private state: AttemptState<Body, Outcome> | undefined;
  private reloading = false;

  constructor(private readonly changed: () => void) {}

  use(state?: AttemptState<Body, Outcome>) {
    if (this.state === state) return;
    this.state?.listeners.delete(this.changed);
    this.state = state;
    state?.listeners.add(this.changed);
  }

  private get attempt() {
    return this.state?.attempt;
  }

  get receipt() {
    return this.state?.receipt;
  }

  clearReceipt() {
    if (this.state) this.state.receipt = undefined;
  }

  get pinned() {
    return !!this.attempt && this.attempt.failure?.kind !== "rejected";
  }

  get submitted() {
    return this.pinned ? this.attempt?.body : undefined;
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

  async submit(body: Body, write: (body: Body) => Promise<Result<Outcome>>, keepReceipt = false) {
    const state = this.state;
    if (this.blocked || !state) return;
    const attempt = { body: this.submitted ?? body };
    state.attempt = attempt;
    state.notify();
    const result = await write(attempt.body).catch((): Failure => ({ kind: "unconfirmed" }));
    if (state.attempt !== attempt) return;
    this.finish(state, attempt, result, keepReceipt);
    return result.kind === "saved" ? result.result : undefined;
  }

  private finish(
    state: AttemptState<Body, Outcome>,
    attempt: Attempt<Body>,
    result: Result<Outcome>,
    keepReceipt: boolean,
  ) {
    if (result.kind === "saved") {
      state.attempt = undefined;
      if (keepReceipt) state.receipt = { body: attempt.body, result: result.result };
    } else {
      state.attempt = { ...attempt, failure: result };
    }
    state.notify();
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
    const state = this.state;
    if (!state || this.reloading) return;
    this.reloading = true;
    this.changed();
    if (await reload().catch(() => false)) state.attempt = undefined;
    this.reloading = false;
    state.notify();
  }
}

function message(failure: Failure) {
  if (failure.kind === "unconfirmed") return "Could not confirm the result. Retry this same request.";
  if (failure.status === 404) return "This project or snapshot is unavailable.";
  if (failure.status === 409)
    return "The project changed or this request conflicts with an earlier save. Reload and check before submitting again.";
  return "Check your entries and try again.";
}
