import type { ReactiveController, ReactiveControllerHost } from "lit";
import { notices, type Outcome } from "../../fleet-data/requests";
import type { Command } from "./models";

export type RunCommand = (command: Command) => Promise<Outcome>;

type State = { readonly status: "idle" | "pending" } | { readonly status: "failed"; readonly notice: string };

/** Each control owns its pending UI, not the lifetime of a command already sent to the service. */
export class ReadingCommand implements ReactiveController {
  private state: State = { status: "idle" };

  constructor(private readonly host: ReactiveControllerHost) {
    host.addController(this);
  }

  get pending() {
    return this.state.status === "pending";
  }

  get notice() {
    return this.state.status === "failed" ? this.state.notice : undefined;
  }

  reset() {
    this.set({ status: "idle" });
  }

  refuse(notice: string) {
    this.set({ status: "failed", notice });
  }

  async send(run: RunCommand, command: Command, done?: () => void) {
    if (this.pending) return;
    const operation: State = { status: "pending" };
    this.set(operation);
    const outcome = await run(command).catch((): Outcome => ({ ok: false, notice: notices.failed }));
    if (this.state !== operation) return;
    if (outcome.ok) {
      this.reset();
      done?.();
    } else this.refuse(outcome.notice);
  }

  hostDisconnected() {
    this.reset();
  }

  private set(state: State) {
    this.state = state;
    this.host.requestUpdate();
  }
}
