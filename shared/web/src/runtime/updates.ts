import { hashKey, type QueryClient } from "@tanstack/query-core";
import type { RequestContext, Resource, ResourceUpdate } from "./contracts";
import { ownerKey } from "./queries";
import type { OwnerStreams } from "./streams";

const MAX_PENDING_UPDATES = 256;

class Replay<T> {
  #latest: Map<string, ResourceUpdate<T>> | undefined = new Map();

  add(update: ResourceUpdate<T>) {
    const latest = this.#latest;
    if (!latest) return;
    latest.delete(update.key);
    if (latest.size === MAX_PENDING_UPDATES) {
      this.#latest = undefined;
    } else {
      latest.set(update.key, update);
    }
  }

  get overflowed() {
    return this.#latest === undefined;
  }

  apply(answer: T) {
    if (this.#latest) {
      for (const update of this.#latest.values()) answer = update.apply(answer);
    }
    return answer;
  }
}

function liveRead<T>(client: QueryClient, resource: Resource<T>) {
  const queryKey = ownerKey(resource.owner.id, resource.key);
  const filters = { queryKey, exact: true };
  let pending: Replay<T> | undefined;

  return {
    async read(context: RequestContext) {
      for (;;) {
        context.signal.throwIfAborted();
        const replay = new Replay<T>();
        pending = replay;
        try {
          const answer = await resource.read(context);
          if (!replay.overflowed) return replay.apply(answer);
          // Too many distinct records: finish the read, but obtain a new baseline rather than
          // show a snapshot known to be missing changes. Never abort a read because of a patch.
        } finally {
          if (pending === replay) pending = undefined;
        }
      }
    },
    receive(update: ResourceUpdate<T>) {
      pending?.add(update);
      const state = client.getQueryState<T>(queryKey);
      if (state?.status === "success" && state.data !== undefined) {
        client.setQueryData<T>(queryKey, update.apply(state.data));
      } else if (state && !pending) {
        // A single record cannot establish a complete answer or clear the last read error.
        void client.invalidateQueries(filters, { cancelRefetch: false });
      }
    },
    markOld: () => void client.invalidateQueries({ ...filters, refetchType: "none" }),
  };
}

interface Subscription {
  readonly read: Resource<unknown>["read"];
  readonly stop: () => void;
  users: number;
}

/** One patch consumer per observed query, even when multiple elements share its read. */
export class ResourceUpdates {
  readonly #subscriptions = new Map<string, Subscription>();

  constructor(private readonly client: QueryClient) {}

  follow<T>(resource: Resource<T>, streams: OwnerStreams) {
    const { owner, updates } = resource;
    if (!owner.changes || !updates) return;
    const key = hashKey(ownerKey(owner.id, resource.key));
    let subscription = this.#subscriptions.get(key);
    if (!subscription) {
      const live = liveRead(this.client, resource);
      const stop = streams.subscribe(owner.id, Object.keys(updates), (notice) => {
        const patch = updates[notice.type]?.(notice);
        if (patch) live.receive(patch);
      });
      subscription = {
        read: live.read,
        stop: () => {
          stop();
          // The owner stream might stay open for other queries while this one misses patches.
          live.markOld();
        },
        users: 0,
      };
      this.#subscriptions.set(key, subscription);
    }
    const followed = subscription;
    followed.users++;
    return {
      // As in Query Core, equal owner and resource keys must identify the same answer type.
      read: followed.read as Resource<T>["read"],
      stop: () => {
        if (--followed.users > 0) return;
        this.#subscriptions.delete(key);
        followed.stop();
      },
    };
  }
}
