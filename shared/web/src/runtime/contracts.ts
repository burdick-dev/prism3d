import type { QueryKey } from "@tanstack/query-core";
import type { Session } from "./session";

/** The runtime prepends the owner ID. A change key matches that key and its descendants. */
export type ResourceKey = QueryKey;

export interface DataOwner {
  readonly id: string;
  readonly changes?: {
    readonly path: string;
    /** App-owned event decoders. Return no keys for a notice the app cannot interpret. */
    readonly events: Readonly<Record<string, (notice: MessageEvent) => readonly ResourceKey[]>>;
  };
}

export interface RequestContext {
  readonly session: Session;
  readonly signal: AbortSignal;
  /** Same-origin, owner-relative request. App definitions interpret status codes and bodies. */
  readonly request: (path: string, init?: Omit<RequestInit, "signal" | "credentials">) => Promise<Response>;
}

export type FetchApi = (url: string, init: RequestInit) => Promise<Response>;

export interface Resource<T> {
  readonly owner: DataOwner;
  readonly key: ResourceKey;
  /** Defaults to five minutes. With a configured stream, it is zero while not connected. */
  readonly staleTime?: number;
  readonly read: (context: RequestContext) => Promise<T>;
}

export type ReadValue<T> =
  | { readonly status: "signed-out" | "not-installed" | "loading" }
  | { readonly status: "ready"; readonly data: T }
  | { readonly status: "failed"; readonly error: Error; readonly data: T | undefined };

export interface WriteEffects {
  invalidate(...keys: readonly ResourceKey[]): void;
  replace<T>(resource: Resource<T>, data: NoInfer<T>): void;
}

export interface Mutation<Input, Outcome> {
  readonly owner: DataOwner;
  /** All writes to one record must use the same key, even across different mutation definitions. */
  readonly record: (input: Input) => ResourceKey;
  readonly write: (input: Input, context: RequestContext) => Promise<Outcome>;
  /** Decide which outcomes change cached answers. A refusal need not invalidate anything. */
  readonly effects?: (outcome: Outcome, input: Input, cache: WriteEffects) => void;
}

export class RuntimeError extends Error {
  constructor(readonly code: "signed-out" | "not-installed" | "session-changed") {
    super(code);
  }
}
