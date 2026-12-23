import type { BrowserRuntime } from "@prism3d/shared/runtime";
import type { ReactiveControllerHost } from "lit";
import type { Problem } from "./file-problems";
import {
  type ImportAttempt,
  type ImportOutcome,
  type ImportWrite,
  type WriteAction,
  writeImport,
} from "./import-attempts";

type State =
  | { status: "idle" }
  | { status: "pending"; attempt: ImportAttempt }
  | { status: "rejected"; problem: Problem }
  | { status: "uncertain"; attempt: ImportAttempt; next: "check" | "resend"; problem: Problem };

export class IntakeTransfer {
  private state: State = { status: "idle" };

  constructor(private readonly host: ReactiveControllerHost) {}

  get pending() {
    return this.state.status === "pending";
  }
  get pinned() {
    return this.state.status === "pending" || this.state.status === "uncertain" ? this.state.attempt : undefined;
  }
  get error() {
    return "problem" in this.state ? this.state.problem : undefined;
  }
  get retryLabel() {
    if (this.state.status !== "uncertain") return undefined;
    return this.state.next === "resend" || this.state.attempt.kind === "manual" ? "Retry import" : "Check receipt";
  }
  reset() {
    this.state = { status: "idle" };
    this.host.requestUpdate();
  }

  get draft() {
    return this.state;
  }

  restore(draft: State) {
    this.state = draft;
    this.host.requestUpdate();
  }

  start(runtime: BrowserRuntime, prepare: () => ImportAttempt, saved: (id: string) => void) {
    if (this.pinned) return;
    let attempt: ImportAttempt;
    try {
      attempt = prepare();
    } catch (cause) {
      this.state = {
        status: "rejected",
        problem: {
          code: "invalid_plan",
          message: cause instanceof Error ? cause.message : "This selection cannot be saved.",
        },
      };
      this.host.requestUpdate();
      return;
    }
    void this.run(runtime, attempt, "save", saved);
  }

  retry(runtime: BrowserRuntime, scope: string | undefined, saved: (id: string) => void) {
    const state = this.state;
    if (state.status !== "uncertain" || state.attempt.scope !== (scope ?? "")) return;
    void this.run(runtime, state.attempt, state.next, saved);
  }

  private async run(runtime: BrowserRuntime, attempt: ImportAttempt, action: WriteAction, saved: (id: string) => void) {
    const processing: State = { status: "pending", attempt };
    this.state = processing;
    this.host.requestUpdate();
    const session = runtime.session;
    const input: ImportWrite = { request: { attempt, action } };
    let result: ImportOutcome;
    try {
      result = await runtime.mutate(writeImport, input);
    } catch {
      result = {
        status: "uncertain",
        next: "check",
        problem: {
          code: "unconfirmed",
          message: "Could not confirm the import. Check the receipt before retrying.",
        },
      };
    } finally {
      input.request = undefined;
    }
    if (this.state !== processing || session !== runtime.session) return;
    if (result.status === "saved") {
      this.reset();
      saved(result.project);
      return;
    }
    this.state = result.status === "uncertain" ? { ...result, attempt } : result;
    this.host.requestUpdate();
  }
}
