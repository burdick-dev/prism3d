import { afterEach } from "bun:test";
import { BrowserRuntime, type ReadValue, type Resource } from "@prism3d/shared/runtime";
import { printersResource } from "../resources";

// This is the runtime boundary; the release transport maps it to the slashless API route.
export const fleetUrl = "/api/printers/";

class Source extends EventTarget {
  closed = false;

  close() {
    this.closed = true;
  }

  connection(type: "open" | "error" | "reset") {
    this.dispatchEvent(new Event(type));
  }

  notice(type: "printer" | "removed" | "sampled", value: unknown) {
    this.dispatchEvent(new MessageEvent(type, { data: JSON.stringify(value) }));
  }
}

interface PendingRead {
  readonly url: string;
  readonly signal: AbortSignal | null | undefined;
  respond(body: unknown, status?: number): void;
}

function reads() {
  const calls: PendingRead[] = [];
  const queue: PendingRead[] = [];
  const waiting = new Map<string, (call: PendingRead) => void>();
  return {
    calls,
    fetch(url: string, { signal }: RequestInit) {
      const { promise, resolve } = Promise.withResolvers<Response>();
      const call: PendingRead = {
        url,
        signal,
        respond: (body, status = 200) => resolve(Response.json(body, { status })),
      };
      calls.push(call);
      const consumer = waiting.get(url);
      if (consumer) {
        waiting.delete(url);
        consumer(call);
      } else {
        queue.push(call);
      }
      return promise;
    },
    next(url = fleetUrl) {
      const index = queue.findIndex((call) => call.url === url);
      if (index >= 0) {
        const [call] = queue.splice(index, 1);
        if (call) return Promise.resolve(call);
      }
      return new Promise<PendingRead>((resolve) => waiting.set(url, resolve));
    },
  };
}

const cleanup = new Set<() => void>();

afterEach(() => {
  for (const stop of cleanup) stop();
  cleanup.clear();
});

export function observe<T>(runtime: BrowserRuntime, resource: Resource<T>) {
  let current: ReadValue<T> | undefined;
  let changed = Promise.withResolvers<void>();
  const subscription = runtime.watch(resource, (answer) => {
    current = answer;
    changed.resolve();
    changed = Promise.withResolvers();
  });
  cleanup.add(subscription.unsubscribe);
  return {
    latest: () => current,
    async when(predicate: (answer: ReadValue<T>) => boolean): Promise<ReadValue<T>> {
      for (;;) {
        if (current && predicate(current)) return current;
        await changed.promise;
      }
    },
    ...subscription,
  };
}

export function fleetRuntime() {
  const http = reads();
  const eventPaths: string[] = [];
  const events = new Source();
  const runtime = new BrowserRuntime({
    installed: [
      { id: "printers", apiBase: "/api/printers/" },
      { id: "host", apiBase: "/api/" },
    ],
    fetch: http.fetch,
    openChanges: (url) => {
      eventPaths.push(url);
      return events;
    },
  });
  runtime.setSession({ epoch: 1, access: { role: "admin", profile: "fleet-fixture", version: 1 } });
  cleanup.add(() => runtime.setSession(null));
  return { runtime, http, eventPaths, events, list: observe(runtime, printersResource) };
}

export const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
