import type { BrowserRuntime } from "@prism3d/shared/runtime";
import type { Draft, Kind, Provider, ProviderId } from "./provider-data";
import { aiProviders, type Outcome, path, provider, signInAddress } from "./responses";
import { ProviderTransport } from "./transport";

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
