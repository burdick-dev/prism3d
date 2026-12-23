import type { BrowserRuntime, ReadValue, Session } from "@prism3d/shared/runtime";
import type { ReactiveController, ReactiveControllerHost } from "lit";
import type { RecoveryTarget } from "./job-display";
import {
  canCheck,
  checkRecovery,
  ineligible,
  mergeRecovery,
  type RecoveryAction,
  type RecoveryView,
  recoveryResource,
  rememberedAttempt,
  sendRecovery,
  unavailable,
} from "./recovery-data";

const pendingInterval = 2_000;
const offerInterval = 5_000;

export class RecoveryController implements ReactiveController {
  view: RecoveryView = unavailable;
  unread = false;
  checking = false;

  private target: RecoveryTarget | null = null;
  private runtime: BrowserRuntime | undefined;
  private session: Session | null = null;
  private reader: ReturnType<BrowserRuntime["watch"]> | undefined;
  private poll: { interval: number; timer: ReturnType<typeof setInterval> } | undefined;
  private operation: object | undefined;

  constructor(
    host: ReactiveControllerHost,
    private readonly changed: () => void,
  ) {
    host.addController(this);
  }

  hostDisconnected() {
    this.reset();
  }

  use(runtime: BrowserRuntime | undefined, target: RecoveryTarget | null) {
    const previous = this.target;
    if (runtime !== this.runtime || previous?.id !== target?.id || previous?.job !== target?.job) {
      this.reset();
    }
    this.runtime = runtime;
    this.target = target;
    const session = runtime?.session ?? null;
    if (session !== this.session) {
      this.reset();
      this.session = session;
    }
    if (this.reader && target?.code && target.code !== previous?.code) this.reader.retry();
    this.observe();
  }

  private reset() {
    this.operation = undefined;
    this.checking = false;
    this.view = unavailable;
    this.unread = false;
    this.reader?.unsubscribe();
    this.reader = undefined;
    this.stopPolling();
  }

  private observe() {
    const { target, runtime } = this;
    if (!target || !runtime || (!target.code && this.view.state !== "pending")) {
      this.reader?.unsubscribe();
      this.reader = undefined;
    } else if (!this.reader) {
      this.reader = runtime.watch(recoveryResource(target), (read) => this.receive(read));
    }
    this.schedulePoll();
  }

  private receive(read: ReadValue<RecoveryView>) {
    const { target, runtime } = this;
    if (!target || !runtime) return;
    if (runtime.session !== this.session) {
      this.session = runtime.session;
      this.operation = undefined;
      this.checking = false;
      this.view = unavailable;
      this.unread = false;
    } else if (this.operation) {
      return;
    }
    if (read.status === "ready") this.view = mergeRecovery(this.view, read.data, target);
    if (read.status === "signed-out") this.view = ineligible;
    this.unread = read.status === "failed";
    this.schedulePoll();
    this.changed();
  }

  private schedulePoll() {
    const interval = this.pollInterval();
    if (interval === this.poll?.interval) return;
    this.stopPolling();
    if (interval) this.poll = { interval, timer: setInterval(() => this.reader?.retry(), interval) };
  }

  private pollInterval() {
    if (!this.reader || this.operation || this.view.state === "ineligible") return 0;
    if (this.view.state === "pending") return pendingInterval;
    return this.target?.code ? offerInterval : 0;
  }

  private stopPolling() {
    clearInterval(this.poll?.timer);
    this.poll = undefined;
  }

  async submit(offer: string, action: RecoveryAction) {
    const { view, target, runtime } = this;
    if (!target || !runtime?.session || this.operation || this.unread || view.state !== "offered") return;
    if (view.offer !== offer || view.code !== target.code || !view.actions.includes(action)) return;
    const saved = rememberedAttempt(target, offer);
    if (saved) {
      this.view = { ...saved, state: "not_confirmed" };
      this.changed();
      return;
    }
    const attempt = { offer, action, code: view.code };
    rememberedAttempt(target, offer, attempt);
    this.view = { ...attempt, state: "sending" };
    const operation = this.begin();
    try {
      const result = await runtime.mutate(sendRecovery, {
        target,
        attempt,
        stillCurrent: () => this.operation === operation && this.target?.code === attempt.code,
      });
      if (this.operation === operation) this.view = result;
    } catch {
      if (this.operation === operation) this.view = { ...attempt, state: "not_confirmed" };
    } finally {
      this.finish(operation);
    }
  }

  async check() {
    const { target, runtime } = this;
    if (!target || !runtime?.session || this.operation || !canCheck(this.view)) return;
    this.checking = true;
    const operation = this.begin();
    try {
      const report = await runtime.mutate(checkRecovery, target);
      if (this.operation !== operation) return;
      this.unread = report === null;
      if (report && this.target) this.view = mergeRecovery(this.view, report, this.target);
    } catch {
      if (this.operation === operation) this.unread = true;
    } finally {
      this.finish(operation);
    }
  }

  private begin() {
    const operation = {};
    this.operation = operation;
    this.schedulePoll();
    this.changed();
    return operation;
  }

  private finish(operation: object) {
    if (this.operation !== operation) return;
    this.operation = undefined;
    this.checking = false;
    this.schedulePoll();
    this.changed();
  }
}
