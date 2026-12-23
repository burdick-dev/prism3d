import type { QueryClient } from "@tanstack/query-core";
import { apiUrl } from "./addresses";
import type { DataOwner } from "./contracts";
import { affected, refresh } from "./queries";

export interface ChangeSource {
  readonly readyState?: number;
  addEventListener(type: string, listener: EventListener): void;
  close(): void;
}
export type OpenChanges = (url: string) => ChangeSource | undefined;
export type RetryStream = (reconnect: () => void) => () => void;
type NoticeListener = (notice: MessageEvent<unknown>) => void;

export const openEventSource: OpenChanges = (url) =>
  typeof EventSource === "undefined" ? undefined : new EventSource(url);

export const retryEventSource: RetryStream = (reconnect) => {
  const timer = setTimeout(reconnect, 3_000);
  return () => clearTimeout(timer);
};

interface Stream {
  source: ChangeSource | undefined;
  cancelRetry: (() => void) | undefined;
  readonly url: string;
  readonly events: NonNullable<DataOwner["changes"]>["events"];
  readonly subscribers: Map<string, Set<NoticeListener>>;
  users: number;
  open: boolean;
}

export class OwnerStreams {
  readonly #streams = new Map<string, Stream>();

  constructor(
    private readonly client: QueryClient,
    private readonly connect: OpenChanges,
    private readonly retry: RetryStream,
  ) {}

  acquire(id: string, base: string, changes: NonNullable<DataOwner["changes"]>): () => void {
    let stream = this.#streams.get(id);
    if (!stream) {
      stream = {
        source: undefined,
        cancelRetry: undefined,
        url: apiUrl(base, changes.path),
        events: changes.events,
        subscribers: new Map(),
        users: 0,
        open: false,
      };
      this.#streams.set(id, stream);
      this.#listen(id, stream);
    }
    const acquired = stream;
    stream.users++;
    return () => {
      if (--acquired.users > 0) return;
      this.#streams.delete(id);
      acquired.cancelRetry?.();
      acquired.source?.close();
      this.#markOld(id);
    };
  }

  isOpen(owner: string) {
    return this.#streams.get(owner)?.open === true;
  }

  subscribe(id: string, types: readonly string[], receive: NoticeListener) {
    const stream = this.#streams.get(id);
    if (!stream) throw new Error(`No change stream acquired for ${id}`);
    for (const type of types) {
      let subscribers = stream.subscribers.get(type);
      if (!subscribers) {
        subscribers = new Set();
        stream.subscribers.set(type, subscribers);
        if (stream.source && !Object.hasOwn(stream.events, type))
          this.#listenForNotice(id, stream, stream.source, type);
      }
      subscribers.add(receive);
    }
    return () => {
      for (const type of types) stream.subscribers.get(type)?.delete(receive);
    };
  }

  #markOld(owner: string) {
    void this.client.invalidateQueries({ queryKey: [owner], refetchType: "none" });
  }

  #listen(id: string, stream: Stream) {
    const source = this.connect(stream.url);
    if (!source) return;
    stream.source = source;

    const listen = (type: string, handle: EventListener) => this.#on(id, stream, source, type, handle);
    const readOwner = () => refresh(this.client, { queryKey: [id] });
    listen("open", () => {
      stream.open = true;
      readOwner();
    });
    listen("error", () => this.#onError(id, stream, source));
    listen("reset", readOwner);
    const notices = new Set([...Object.keys(stream.events), ...stream.subscribers.keys()]);
    for (const type of notices) this.#listenForNotice(id, stream, source, type);
  }

  #on(id: string, stream: Stream, source: ChangeSource, type: string, handle: EventListener) {
    source.addEventListener(type, (event) => {
      if (this.#streams.get(id) === stream && stream.source === source) handle(event);
    });
  }

  #listenForNotice(id: string, stream: Stream, source: ChangeSource, type: string) {
    this.#on(id, stream, source, type, (event) => {
      if (!(event instanceof MessageEvent)) return;
      if (Object.hasOwn(stream.events, type)) {
        const keys = stream.events[type]?.(event);
        if (keys?.length) refresh(this.client, affected(id, keys));
      }
      for (const receive of [...(stream.subscribers.get(type) ?? [])]) receive(event);
    });
  }

  #onError(id: string, stream: Stream, source: ChangeSource) {
    const wasOpen = stream.open;
    stream.open = false;
    this.#markOld(id);
    // Check visible cached answers once when the live connection is lost, so a failed read can
    // warn about the retained result. A first read already on its way doesn't need restarting.
    if (wasOpen) refresh(this.client, { queryKey: [id], predicate: (query) => query.state.data !== undefined });
    // A dropped stream reconnects natively; an HTTP failure can leave EventSource terminally CLOSED.
    if (source.readyState !== 2) return;
    stream.source = undefined;
    stream.cancelRetry = this.retry(() => {
      stream.cancelRetry = undefined;
      if (this.#streams.get(id) === stream) this.#listen(id, stream);
    });
  }
}
