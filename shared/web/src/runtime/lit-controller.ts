import type { ReactiveController, ReactiveControllerHost } from "lit";
import type { ReadValue, Resource } from "./contracts";
import type { BrowserRuntime } from "./runtime";

/** The element calls use from willUpdate when its public inputs change. */
export class ResourceController<T> implements ReactiveController {
  value: ReadValue<T> | undefined;
  #connected = false;
  #inputs: { runtime: BrowserRuntime; resource: Resource<T> } | undefined;
  #reader: ReturnType<BrowserRuntime["watch"]> | undefined;

  constructor(private readonly host: ReactiveControllerHost) {
    host.addController(this);
  }

  use(runtime: BrowserRuntime | undefined, resource: Resource<T> | undefined) {
    this.#stop();
    this.value = undefined;
    this.#inputs = runtime && resource ? { runtime, resource } : undefined;
    if (this.#connected) this.#start();
  }

  retry() {
    this.#reader?.retry();
  }

  hostConnected() {
    this.#connected = true;
    this.host.requestUpdate();
  }

  hostUpdate() {
    if (this.#connected && !this.#reader) this.#start();
  }

  hostDisconnected() {
    this.#connected = false;
    this.#stop();
  }

  #start() {
    const inputs = this.#inputs;
    if (!inputs) return;
    this.#reader = inputs.runtime.watch(inputs.resource, (value) => {
      this.value = value;
      this.host.requestUpdate();
    });
  }

  #stop() {
    this.#reader?.unsubscribe();
    this.#reader = undefined;
  }
}
