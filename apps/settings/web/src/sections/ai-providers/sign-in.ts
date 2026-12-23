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

  async submit() {
    if (
      this.step.at !== "paste" ||
      !this.step.address.trim() ||
      !this.current() ||
      this.link.status !== "ready" ||
      this.step.failure?.code === "usage_limit"
    )
      return;
    const controller = new AbortController();
    this.finish = controller;
    const address = this.step.address.trim();
    this.step = { at: "finishing" };
    this.actions.update();
    const outcome = await this.api.finish(address, controller.signal);
    this.finish = undefined;
    if (!this.current()) return;
    if (outcome.status === "ok") return this.actions.saved(outcome.data);
    const why =
      outcome.status === "failed" && outcome.problem.code === "provider_changed" ? outcome.problem : undefined;
    if ((outcome.status === "stopped" || why) && (await this.actions.settled(why))) return;
    if (!this.current()) return;
    const failure = outcome.status === "failed" ? outcome.problem : undefined;
    if (outcome.status === "failed" && outcome.http === 401) return this.actions.signIn();
    this.step = {
      at: "paste",
      address: "",
      failure:
        outcome.status === "failed" && outcome.http && failure
          ? { ...failure, message: `${failure.message} Nothing was saved.` }
          : failure,
    };
    // The previous attempt is single-use, even if the finish was refused or stopped.
    await this.renew();
  }
}
