import type { BrowserRuntime, RequestContext, ResourceKey } from "@prism3d/shared/runtime";
import {
  aiProviders,
  type Draft,
  failed,
  host,
  type Kind,
  type Outcome,
  type Provider,
  type ProviderId,
  type Providers,
  path,
  provider,
  type Request,
  read,
  readFailed,
  response,
  signInAddress,
} from "./responses";

const chatgpt = "ai/chatgpt/sign-in";
const invoiceChoices = ["ai", "models", "invoice"] as const;

function providerForm(kind: Kind, draft: Draft, editing: Provider | undefined, confirming: boolean) {
  const input = { key: draft.key.trim() || undefined, revision: editing?.updated_at };
  if (kind !== "openai_compatible") return input;
  const address = draft.address.trim();
  const confirmed_host = confirming
    ? URL.parse(address)?.host
    : editing?.address === address
      ? (editing.confirmed_host ?? undefined)
      : undefined;
  return { ...input, address, confirmed_host };
}

export function providerApi(runtime: BrowserRuntime) {
  const transport = new ProviderTransport(runtime);
  return {
    readAgain: () => transport.readAgain(),
    save(kind: Kind, draft: Draft, editing: Provider | undefined, confirming: boolean, signal: AbortSignal) {
      const input = providerForm(kind, draft, editing, confirming);
      return transport.run({
        record: providerRecord(kind, editing?.id),
        request: {
          path: editing ? providerPath(editing.id) : path,
          method: editing ? "PUT" : "POST",
          body: editing ? input : { kind, ...input },
          redact: [input.key ?? ""],
        },
        fallback: editing ? "Could not change the provider." : "Could not connect the provider.",
        decode: async (res) => provider(await res.json()),
        signal,
        affected: (outcome) => {
          if (outcome.status !== "ok") return [];
          // Only moving a connection drops saved choices; a key-only edit leaves them intact.
          return editing && editing.address !== outcome.data.address
            ? [aiProviders.key, invoiceChoices]
            : [aiProviders.key];
        },
      });
    },
    remove(saved: Provider) {
      return transport.run({
        record: providerRecord(saved.kind, saved.id),
        request: { path: providerPath(saved.id), method: "DELETE" },
        fallback: "Could not remove the provider.",
        decode: (res) => {
          if (res.status !== 204) throw new TypeError("Expected an empty reply");
        },
        affected: (outcome) =>
          outcome.status === "ok" || (outcome.status === "failed" && outcome.http === 404)
            ? [aiProviders.key, invoiceChoices]
            : [],
      });
    },
    start(replacing: Provider | undefined, signal: AbortSignal) {
      return transport.run({
        record: providerRecord("chatgpt"),
        request: {
          path: chatgpt,
          method: "POST",
          body: replacing ? { replacing: { id: replacing.id, revision: replacing.updated_at } } : {},
        },
        fallback: "Could not start the ChatGPT sign-in.",
        decode: async (res) => signInAddress(await res.json()),
        signal,
      });
    },
    finish(address: string, signal: AbortSignal) {
      const query = URL.parse(address)?.searchParams;
      return transport.run({
        record: providerRecord("chatgpt"),
        request: {
          path: `${chatgpt}/finish`,
          method: "POST",
          body: { address },
          redact: [address, query?.get("code") ?? "", query?.get("state") ?? ""],
        },
        fallback: "Could not finish the ChatGPT sign-in.",
        decode: async (res) => provider(await res.json()),
        signal,
        affected: providerChanges,
      });
    },
  };
}

function providerChanges(outcome: Outcome<unknown>) {
  return outcome.status === "ok" ? [aiProviders.key] : [];
}

function providerRecord(kind: Kind, id?: ProviderId) {
  // ChatGPT has only one personal connection; finish cannot identify it from the pasted address.
  return ["ai", "provider", kind === "openai_compatible" ? (id ?? kind) : kind];
}

function providerPath(id: ProviderId) {
  return `${path}/${encodeURIComponent(id)}`;
}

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

class ProviderTransport {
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
