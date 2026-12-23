import type { BrowserRuntime, ReadValue, Resource } from "@prism3d/shared/runtime";
import type { ReactiveController, ReactiveControllerHost } from "lit";
import type { InventoryAnswer } from "./slot-inventory";

type Subscription = {
  value?: ReadValue<InventoryAnswer>;
  reader: ReturnType<BrowserRuntime["watch"]>;
};

/** Keep one observed answer per visible manual holder or opened sensor slot. */
export class SlotReads implements ReactiveController {
  private runtime: BrowserRuntime | undefined;
  private readonly readers = new Map<string, Subscription>();

  constructor(private readonly host: ReactiveControllerHost) {
    host.addController(this);
  }

  hostConnected() {
    this.host.requestUpdate();
  }

  hostDisconnected() {
    for (const { reader } of this.readers.values()) reader.unsubscribe();
    this.readers.clear();
  }

  sync(runtime: BrowserRuntime | undefined, resources: ReadonlyMap<string, Resource<InventoryAnswer>>) {
    if (runtime !== this.runtime) this.hostDisconnected();
    this.runtime = runtime;
    for (const [key, { reader }] of this.readers) {
      if (resources.has(key)) continue;
      reader.unsubscribe();
      this.readers.delete(key);
    }
    if (!runtime) return;
    for (const [key, resource] of resources) {
      if (this.readers.has(key)) continue;
      let current: ReadValue<InventoryAnswer> | undefined;
      const reader = runtime.watch(resource, (value) => {
        current = value;
        const subscription = this.readers.get(key);
        if (subscription) {
          subscription.value = value;
          this.host.requestUpdate();
        }
      });
      this.readers.set(key, { reader, ...(current === undefined ? {} : { value: current }) });
    }
  }

  value(key: string) {
    return this.readers.get(key)?.value;
  }

  retry(key: string) {
    this.readers.get(key)?.reader.retry();
  }
}
