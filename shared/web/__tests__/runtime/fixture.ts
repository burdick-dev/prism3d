import { afterEach } from "bun:test";
import {
  BrowserRuntime,
  type DataOwner,
  type FetchApi,
  type ReadValue,
  type Resource,
  type RuntimeOptions,
  type Session,
} from "../../src/runtime";

export const alice: Session = { epoch: 1, access: { role: "admin", profile: "alice", version: 0 } };
export const bob: Session = {
  epoch: 2,
  access: { role: "member", profile: "bob", version: 0, printer_ids: ["north"] },
};

const runtimes = new Set<BrowserRuntime>();
afterEach(() => {
  for (const runtime of runtimes) runtime.setSession(null);
  runtimes.clear();
});

export const inventory: DataOwner = {
  id: "inventory",
  changes: {
    path: "events",
    events: {
      records: ({ data }) => {
        const { ids } = JSON.parse(data) as { ids?: string[] };
        return ids?.map((id) => ["records", id]) ?? [["records"]];
      },
    },
  },
};

export const machines: DataOwner = { ...inventory, id: "machines" };

export function fixture(runtimeOptions: Partial<RuntimeOptions> = {}) {
  const http = requests();
  const streams: TestSource[] = [];
  const runtime = new BrowserRuntime({
    installed: [
      { id: "inventory", apiBase: "/api/inventory/" },
      { id: "machines", apiBase: "/api/machines/" },
    ],
    fetch: http.fetch,
    openChanges: (url) => {
      const source = new TestSource(url);
      streams.push(source);
      return source;
    },
    ...runtimeOptions,
  });
  runtimes.add(runtime);
  runtime.setSession(alice);
  return { runtime, http, streams, streamAt: (index = 0) => required(streams[index]) };
}

export class TestSource extends EventTarget {
  closed = false;
  readyState = 0;
  constructor(readonly url: string) {
    super();
  }
  close() {
    this.closed = true;
    this.readyState = 2;
  }
  emit(type: string) {
    this.dispatchEvent(new Event(type));
  }
  change(ids?: string[]) {
    this.dispatchEvent(new MessageEvent("records", { data: JSON.stringify({ ids }) }));
  }
}

interface RequestAt {
  readonly url: string;
  readonly init: RequestInit;
  reply(data: unknown, status?: number): void;
  fail(error: Error): void;
}

function requests() {
  const seen: RequestAt[] = [];
  const waiting = new Map<number, (call: RequestAt) => void>();
  const fetch: FetchApi = (url, init) => {
    const { promise, resolve, reject } = Promise.withResolvers<Response>();
    const call = {
      url,
      init,
      reply: (data: unknown, status = 200) => resolve(Response.json(data, { status })),
      fail: reject,
    };
    const index = seen.push(call) - 1;
    waiting.get(index)?.(call);
    waiting.delete(index);
    return promise;
  };
  return {
    fetch,
    seen,
    at(index: number) {
      const found = seen[index];
      if (found) return Promise.resolve(found);
      return new Promise<RequestAt>((resolve) => waiting.set(index, resolve));
    },
  };
}

export interface RecordValue {
  readonly name: string;
}

export function record(id: string, owner = inventory): Resource<RecordValue> {
  return {
    owner,
    key: ["records", id],
    async read({ request }) {
      const response = await request(`records/${encodeURIComponent(id)}`);
      if (!response.ok) throw new ReadFailure(response.status);
      return response.json();
    },
  };
}

export class ReadFailure extends Error {
  constructor(readonly code: number) {
    super(`HTTP ${code}`);
  }
}

export function reader<T>(runtime: BrowserRuntime, resource: Resource<T>) {
  const values: ReadValue<T>[] = [];
  let notify: (() => void) | undefined;
  const subscription = runtime.watch(resource, (value) => {
    values.push(value);
    notify?.();
  });
  return {
    ...subscription,
    values,
    async until(match: (value: ReadValue<T>) => boolean) {
      const current = () => values.findLast(match);
      while (!current())
        await new Promise<void>((resolve) => {
          notify = resolve;
        });
      notify = undefined;
      return current();
    },
    ready(name: string) {
      return this.until((value) => value.status === "ready" && JSON.stringify(value.data) === JSON.stringify({ name }));
    },
  };
}

export const settle = () => new Promise<void>((resolve) => setImmediate(resolve));

export function required<T>(value: T | undefined): T {
  if (value === undefined) throw new Error("Expected the fixture to have produced a value");
  return value;
}
