import type { providerApi } from "./api";
import type { Problem, Provider } from "./provider-data";

type Link =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly address: string }
  | { readonly status: "failed"; readonly problem: Problem };
type Step =
  | { readonly at: "open" }
  | { readonly at: "finishing" }
  | { readonly at: "paste"; readonly address: string; readonly failure?: Problem | undefined };

type FinishOutcome = Awaited<ReturnType<ReturnType<typeof providerApi>["finish"]>>;
type Unfinished = Exclude<FinishOutcome, { status: "ok" }>;

type Actions = {
  readonly update: () => void;
  readonly current: () => boolean;
  readonly signIn: () => void;
  readonly saved: (provider: Provider) => void;
  readonly settled: (why?: Problem) => Promise<boolean>;
};

/** The host opens an attempt. Only the address deliberately pasted by the person finishes it. */
export class ChatgptFlow {
  link: Link = { status: "loading" };
  step: Step = { at: "open" };
  private start: AbortController | undefined;
  private finish: AbortController | undefined;
  private active = true;

  constructor(
    private readonly api: ReturnType<typeof providerApi>,
    readonly replacing: Provider | undefined,
    private readonly actions: Actions,
  ) {}

  dispose() {
    this.active = false;
    this.start?.abort();
    this.finish?.abort();
  }

  private current() {
    return this.active && this.actions.current();
  }

  async renew() {
    if (this.start || !this.current()) return;
    const controller = new AbortController();
    this.start = controller;
    this.link = { status: "loading" };
    this.actions.update();
    const result = await this.api.start(this.replacing, controller.signal);
    this.start = undefined;
    if (!this.current()) return;
    if (result.status === "ok") this.link = { status: "ready", address: result.data };
    if (result.status === "failed") {
      this.link = { status: "failed", problem: result.problem };
      if (result.http === 401) this.actions.signIn();
    }
    this.actions.update();
  }

  open() {
    this.step = { at: "open" };
    this.actions.update();
  }

  paste(address = "") {
    this.step = { at: "paste", address };
    this.actions.update();
  }

  stop() {
    this.finish?.abort();
  }

  get finishableAddress() {
    if (this.step.at !== "paste" || this.link.status !== "ready" || this.step.failure?.code === "usage_limit")
      return "";
    return this.step.address.trim();
  }

  async submit() {
    const address = this.finishableAddress;
    if (!address || !this.current()) return;
    const controller = new AbortController();
    this.finish = controller;
    this.step = { at: "finishing" };
    this.actions.update();
    const outcome = await this.api.finish(address, controller.signal);
    this.finish = undefined;
    await this.handleFinish(outcome);
  }

  private async handleFinish(outcome: FinishOutcome) {
    if (!this.current()) return;
    if (outcome.status === "ok") return this.actions.saved(outcome.data);
    if (await this.reconcile(outcome)) return;
    if (!this.current()) return;
    if (outcome.status === "failed" && outcome.http === 401) return this.actions.signIn();
    this.step = { at: "paste", address: "", failure: finishFailure(outcome) };
    // The previous attempt is single-use, even if the finish was refused or stopped.
    await this.renew();
  }

  private reconcile(outcome: Unfinished) {
    if (outcome.status === "stopped") return this.actions.settled();
    if (outcome.problem.code === "provider_changed") return this.actions.settled(outcome.problem);
    return false;
  }
}

function finishFailure(outcome: Unfinished) {
  if (outcome.status === "stopped") return undefined;
  const { problem, http } = outcome;
  return http ? { ...problem, message: `${problem.message} Nothing was saved.` } : problem;
}
