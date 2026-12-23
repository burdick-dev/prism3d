import {
  type BrowserRuntime,
  type ReadValue,
  type Resource,
  type ResourceKey,
  RuntimeError,
  runtimeFor,
} from "@prism3d/shared/runtime";
import { filament } from "./changes";
import { SignedOut } from "./errors";

export { keys } from "./keys";
export const unread = "The filament catalog could not be read. Reload the page to try again.";
export const unreadSpools = "Your spools could not be read. Reload the page to try again.";

type ResourceOptions<T> = Pick<Resource<T>, "staleTime" | "reportRefreshing" | "reconcile">;

export function resource<T>(key: ResourceKey, read: Resource<T>["read"], options?: ResourceOptions<T>): Resource<T> {
  return { owner: filament, key, read, ...options };
}

export function readValue<T>(state: ReadValue<T> | undefined, failed = unread) {
  return {
    value: state?.status === "ready" || state?.status === "failed" ? (state.data ?? null) : null,
    error: state?.status === "failed" && !(state.error instanceof SignedOut) ? failed : null,
  };
}

/** Resolve a short-lived read (such as a search choice) through the same runtime and key. */
export function readOnce<T>(
  definition: Resource<T>,
  signal?: AbortSignal,
  runtime: BrowserRuntime = runtimeFor(document),
): Promise<T> {
  let cleanup: (() => void) | undefined;
  return new Promise<T>((resolve, reject) => {
    signal?.throwIfAborted();
    const abort = () => reject(signal?.reason);
    const reader = runtime.watch(definition, (state) => {
      if (state.status === "ready") resolve(state.data);
      else if (state.status === "failed") reject(state.error);
      else if (state.status !== "loading") reject(new RuntimeError(state.status));
    });
    signal?.addEventListener("abort", abort, { once: true });
    cleanup = () => {
      signal?.removeEventListener("abort", abort);
      reader.unsubscribe();
    };
  }).finally(() => cleanup?.());
}
