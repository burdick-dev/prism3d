import type { BrowserRuntime, RequestContext, ResourceKey } from "@prism3d/shared/runtime";
import type { Providers } from "./provider-data";
import { aiProviders, failed, host, type Outcome, type Request, read, readFailed, response } from "./responses";

type Operation<T> = {
  readonly record: readonly string[];
  readonly request: Request;
  readonly fallback: string;
  readonly decode: (response: Response) => Promise<T> | T;
  readonly signal?: AbortSignal;
  readonly affected?: (outcome: Outcome<T>) => readonly ResourceKey[];
};

/** Drop the operation from MutationCache's closure as soon as it starts; it can contain a draft key or callback. */
function takeOnce<T>(operation: (context: RequestContext) => Promise<T>) {
  let queued: typeof operation | undefined = operation;
  return (context: RequestContext) => {
    const run = queued;
    queued = undefined;
    if (!run) throw new Error("AI provider operation already started");
    return run(context);
  };
}

export class ProviderTransport {
  private readonly session: BrowserRuntime["session"];

  constructor(private readonly runtime: BrowserRuntime) {
    this.session = runtime.session;
  }

  async run<T>({ request, fallback, decode, signal, affected, record }: Operation<T>): Promise<Outcome<T>> {
    if (this.runtime.session !== this.session || signal?.aborted) return { status: "stopped" };
    const write = takeOnce<Outcome<T>>(async (context) => {
      if (signal?.aborted) return { status: "stopped" };
      const answer = response(context, request, fallback)
        .then(async (res): Promise<Outcome<T>> => ({ status: "ok", data: await decode(res) }))
        .catch((error: unknown) => failed(error, fallback));
      return signal ? this.stopWaiting(answer, signal, affected) : answer;
    });
    return this.runtime
      .mutate(
        {
          owner: host,
          record: () => record,
          write: (_, context) => write(context),
          effects: (outcome, _, cache) => {
            if (affected) cache.invalidate(...affected(outcome));
          },
        },
        undefined,
      )
      .catch((error: unknown) => failed(error, fallback));
  }

  async readAgain(): Promise<Outcome<Providers>> {
    if (this.runtime.session !== this.session) return { status: "stopped" };
    // An explicit reconciliation needs the completed answer (including an unchanged list). The
    // controller's retry is fire-and-forget. Publish this complete read into its existing cache.
    return this.runtime
      .mutate<undefined, Outcome<Providers>>(
        {
          owner: host,
          record: () => aiProviders.key,
          write: async (_, context) => ({ status: "ok", data: await read(context) }),
          effects: (outcome, _, cache) => {
            if (outcome.status === "ok") cache.replace(aiProviders, outcome.data);
          },
        },
        undefined,
      )
      .catch((error: unknown) => failed(error, readFailed));
  }

  private stopWaiting<T>(
    answer: Promise<Outcome<T>>,
    signal: AbortSignal,
    affected: Operation<T>["affected"],
  ): Promise<Outcome<T>> {
    const stopped = Promise.withResolvers<Outcome<T>>();
    const cancel = () => stopped.resolve({ status: "stopped" });
    const settled = answer.then((outcome) => {
      signal.removeEventListener("abort", cancel);
      if (signal.aborted && affected) this.refreshAfterLateSave(affected(outcome));
      return outcome;
    });
    if (signal.aborted) cancel();
    else signal.addEventListener("abort", cancel, { once: true });
    // The runtime owns the transport signal. Stop the editor's wait, not the session's other work.
    return Promise.race([settled, stopped.promise]);
  }

  private refreshAfterLateSave(keys: readonly ResourceKey[]) {
    if (this.runtime.session !== this.session || keys.length === 0) return;
    void this.runtime
      .mutate(
        {
          owner: host,
          record: () => aiProviders.key,
          write: async () => null,
          effects: (_, __, cache) => cache.invalidate(...keys),
        },
        undefined,
      )
      .catch(() => {
        // The session may end while the refresh is being scheduled.
      });
  }
}
