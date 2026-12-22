import { hashKey, type QueryClient } from "@tanstack/query-core";
import {
  type Mutation,
  type RequestContext,
  type Resource,
  type ResourceKey,
  RuntimeError,
  type WriteEffects,
} from "./contracts";
import { affected, ownerKey, refresh } from "./queries";

function requireCurrent(signal: AbortSignal) {
  if (signal.aborted) throw new RuntimeError("session-changed");
}

export function write<Input, Outcome>(
  client: QueryClient,
  definition: Mutation<Input, Outcome>,
  input: Input,
  context: RequestContext,
): Promise<Outcome> {
  const owner = definition.owner.id;
  const result = client
    .getMutationCache()
    .build(client, {
      scope: { id: hashKey(ownerKey(owner, definition.record(input))) },
      networkMode: "always",
      mutationFn: async (value: Input) => {
        requireCurrent(context.signal);
        try {
          return await definition.write(value, context);
        } finally {
          requireCurrent(context.signal);
        }
      },
      onSuccess: (outcome, value) => {
        requireCurrent(context.signal);
        applyEffects(client, owner, (effects) => definition.effects?.(outcome, value, effects));
      },
    })
    .execute(input);
  // Clearing Query Core's mutation cache discards paused mutations without settling them.
  // Release their callers on session replacement, including transports that ignore abort.
  return new Promise((resolve, reject) => {
    const abort = () => reject(new RuntimeError("session-changed"));
    context.signal.addEventListener("abort", abort, { once: true });
    void result.then(resolve, reject).finally(() => context.signal.removeEventListener("abort", abort));
  });
}

function applyEffects(client: QueryClient, owner: string, apply: (effects: WriteEffects) => void) {
  const keys: ResourceKey[] = [];
  const replaced: ResourceKey[] = [];
  apply({
    invalidate: (...affected) => keys.push(...affected),
    replace<T>(resource: Resource<T>, data: T) {
      if (resource.owner.id !== owner) throw new TypeError("A mutation can only replace its owner's data");
      const queryKey = ownerKey(owner, resource.key);
      void client.cancelQueries({ queryKey, exact: true });
      client.setQueryData<T>(queryKey, data);
      replaced.push(resource.key);
    },
  });
  if (keys.length || replaced.length) refresh(client, affected(owner, keys, replaced));
}
