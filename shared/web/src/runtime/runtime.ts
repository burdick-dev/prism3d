import { hashKey, QueryClient } from "@tanstack/query-core";
import type { HelpPublication } from "../help/publication";
import { AppAddresses, apiUrl, type InstalledApi } from "./addresses";
import {
  type FetchApi,
  type Mutation,
  type ReadValue,
  type RequestContext,
  type Resource,
  RuntimeError,
} from "./contracts";
import { observe, sameValue } from "./queries";
import type { Session } from "./session";
import { type OpenChanges, OwnerStreams, openEventSource, type RetryStream, retryEventSource } from "./streams";
import { ResourceUpdates } from "./updates";
import { write } from "./writes";

export interface InstalledApp extends InstalledApi {
  readonly help?: HelpPublication;
}

export interface RuntimeOptions {
  readonly installed: readonly InstalledApp[];
  readonly ingressPath?: string;
  readonly fetch?: FetchApi;
  readonly openChanges?: OpenChanges;
  readonly retryStream?: RetryStream;
  /** The document host looks up tags in installed, built publications. */
  readonly placeElement?: (owner: string, tag: string) => Promise<HTMLElement>;
}

interface Lifetime {
  readonly session: Session;
  readonly client: QueryClient;
  readonly abort: AbortController;
  readonly streams: OwnerStreams;
  readonly updates: ResourceUpdates;
}

interface Reader {
  attach(): void;
  detach(): void;
}

export class BrowserRuntime {
  readonly #addresses: AppAddresses;
  readonly #readers = new Set<Reader>();
  #lifetime: Lifetime | undefined;
  #identity = hashKey([null]);

  constructor(private readonly options: RuntimeOptions) {
    this.#addresses = new AppAddresses(options.ingressPath ?? "", options.installed);
  }

  get session() {
    return this.#lifetime?.session ?? null;
  }

  /** The release selects these publications, independently of network availability. */
  get installed() {
    return this.options.installed;
  }

  apiBase(owner: string) {
    return this.#addresses.apiBase(owner);
  }

  async place(owner: string, tag: string) {
    if (!this.apiBase(owner)) throw new RuntimeError("not-installed");
    if (!this.options.placeElement) throw new TypeError("The document has no element publications");
    return this.options.placeElement(owner, tag);
  }

  /** The host supplies verified permissions; null detaches all data while access is not established. */
  setSession(session: Session | null) {
    const identity = hashKey([session]);
    if (this.#identity === identity) return;
    this.#identity = identity;

    for (const reader of this.#readers) reader.detach();
    const previous = this.#lifetime;
    this.#lifetime = session ? this.#createLifetime(session) : undefined;
    previous?.abort.abort();
    previous?.client.unmount();
    previous?.client.clear();
    for (const reader of this.#readers) reader.attach();
  }

  watch<T>(resource: Resource<T>, publish: (value: ReadValue<T>) => void) {
    let previous: ReadValue<T> | undefined;
    const emit = (value: ReadValue<T>) => {
      if (sameValue(previous, value)) return;
      previous = value;
      publish(value);
    };
    let stop: (() => void) | undefined;
    let retry = () => {};
    const base = this.apiBase(resource.owner.id);
    const reader: Reader = {
      attach: () => {
        if (stop) return;
        const lifetime = this.#lifetime;
        if (!base || !lifetime) {
          emit({ status: base ? "signed-out" : "not-installed" });
          return;
        }
        const attached = this.#observe(lifetime, base, resource, emit);
        stop = attached.stop;
        retry = attached.retry;
        attached.start();
      },
      detach: () => {
        stop?.();
        stop = undefined;
        retry = () => {};
      },
    };
    this.#readers.add(reader);
    reader.attach();
    return {
      retry: () => retry(),
      unsubscribe: () => {
        this.#readers.delete(reader);
        reader.detach();
      },
    };
  }

  async mutate<Input, Outcome>(definition: Mutation<Input, Outcome>, input: Input): Promise<Outcome> {
    const base = this.apiBase(definition.owner.id);
    if (!base) throw new RuntimeError("not-installed");
    const lifetime = this.#lifetime;
    if (!lifetime) throw new RuntimeError("signed-out");
    return write(lifetime.client, definition, input, this.#context(lifetime, base, lifetime.abort.signal));
  }

  #createLifetime(session: Session): Lifetime {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, networkMode: "always", gcTime: 30 * 60_000 } },
    });
    client.mount();
    return {
      client,
      session,
      abort: new AbortController(),
      streams: new OwnerStreams(
        client,
        this.options.openChanges ?? openEventSource,
        this.options.retryStream ?? retryEventSource,
      ),
      updates: new ResourceUpdates(client),
    };
  }

  #observe<T>(lifetime: Lifetime, base: string, resource: Resource<T>, publish: (value: ReadValue<T>) => void) {
    const { owner } = resource;
    const release = owner.changes ? lifetime.streams.acquire(owner.id, base, owner.changes) : undefined;
    const updates = lifetime.updates.follow(resource, lifetime.streams);
    const observed = observe(
      lifetime.client,
      updates ? { ...resource, read: updates.read } : resource,
      (signal) => this.#context(lifetime, base, signal),
      () => !lifetime.streams.isOpen(owner.id),
      publish,
    );
    return {
      ...observed,
      stop: () => {
        observed.stop();
        updates?.stop();
        release?.();
      },
    };
  }

  #context(lifetime: Lifetime, base: string, signal: AbortSignal): RequestContext {
    const request = this.options.fetch ?? globalThis.fetch;
    return {
      session: lifetime.session,
      signal,
      request: (path, init) => {
        const pending = init?.signal ? AbortSignal.any([signal, init.signal]) : signal;
        pending.throwIfAborted();
        return request(apiUrl(base, path), { cache: "no-store", ...init, signal: pending, credentials: "same-origin" });
      },
    };
  }
}

const runtimes = new WeakMap<Document, BrowserRuntime>();

/** Called by the document host, not by a layout or a published element. */
export function installRuntime(document: Document, options: RuntimeOptions): BrowserRuntime {
  if (runtimes.has(document)) throw new TypeError("A runtime is already installed for this document");
  const runtime = new BrowserRuntime(options);
  runtimes.set(document, runtime);
  return runtime;
}

export function runtimeFor(document: Document): BrowserRuntime {
  const runtime = runtimes.get(document);
  if (!runtime) throw new TypeError("The document host has not installed a runtime");
  return runtime;
}
