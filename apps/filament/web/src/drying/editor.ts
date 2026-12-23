import { type BrowserRuntime, type Mutation, RuntimeError, runtimeFor } from "@prism3d/shared/runtime";
import { LitElement, type PropertyDeclarations, type PropertyValues } from "lit";
import { SignedOut } from "../data/errors";
import { banner } from "../ui";

export abstract class DryingElement extends LitElement {
  protected get runtime() {
    return runtimeFor(this.ownerDocument);
  }

  protected override createRenderRoot() {
    return this;
  }
}

type Failure = { ok: false; error: string; code?: string };
type Result = { ok: true } | Failure;
type State = { status: "idle" | "saving" } | { status: "failed"; failure: Failure };

/** Only editor state is local; reads and invalidations belong to the runtime. */
export class SaveState {
  private state: State = { status: "idle" };
  private generation = 0;

  constructor(private readonly host: LitElement) {}

  get busy() {
    return this.state.status === "saving";
  }

  get blocked() {
    return this.busy || (this.state.status === "failed" && this.state.failure.code === "conflict");
  }

  notice() {
    return this.state.status === "failed" ? banner(this.state.failure.error, this.state.failure.code) : null;
  }

  reset() {
    this.generation++;
    this.state = { status: "idle" };
  }

  async run<Input, Outcome extends Result>(
    runtime: BrowserRuntime,
    mutation: Mutation<Input, Outcome>,
    input: Input,
    done: () => void,
  ) {
    if (this.blocked || runtime.session?.access.role === "guest") return;
    const mine = this.generation;
    const access = runtime.session;
    const current = () => this.host.isConnected && mine === this.generation && access === runtime.session;
    this.state = { status: "saving" };
    this.host.requestUpdate();
    try {
      const outcome = await runtime.mutate(mutation, input);
      if (!current()) return;
      this.state = outcome.ok ? { status: "idle" } : { status: "failed", failure: outcome };
      if (outcome.ok) done();
    } catch (error) {
      if (!current()) return;
      this.state =
        error instanceof RuntimeError || error instanceof SignedOut
          ? { status: "idle" }
          : {
              status: "failed",
              failure: { ok: false, error: "The change could not be saved. Try again.", code: "save_failed" },
            };
    } finally {
      if (current()) this.host.requestUpdate();
    }
  }
}

export abstract class DryingEditor extends DryingElement {
  static override properties: PropertyDeclarations = { onClose: { attribute: false } };

  declare onClose: () => void;
  protected readonly change = new SaveState(this);
  private session: BrowserRuntime["session"] = null;

  protected readonly close = () => {
    if (!this.change.busy) this.onClose?.();
  };

  protected override willUpdate(changed: PropertyValues<this>) {
    super.willUpdate(changed);
    const session = this.runtime.session;
    if (session === this.session) return;
    if (this.session !== null) this.onClose?.();
    this.session = session;
    this.change.reset();
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.change.reset();
  }
}
