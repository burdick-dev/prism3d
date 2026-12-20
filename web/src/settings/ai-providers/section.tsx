import { useCallback } from "react";
import { Banner, Button } from "../../ui";
import { SettingsHeading } from "../heading";
import { useResource } from "../home-assistant/use-resource";
import { signInToSettings } from "../paths";
import { type Kind, kindLabel, type Provider, type Providers, providerName, readProviders } from "./api";
import { ConfirmHost, ConnectForm, Connecting } from "./connect-form";
import { ProviderDetails } from "./provider";
import { useProviders } from "./use-providers";
import "./ai-providers.css";

export function AiProviders() {
  const read = useCallback((signal: AbortSignal) => readProviders(signal), []);
  const { result, retry } = useResource(read);
  return (
    <section className="settings-card ai-settings" aria-label="AI providers">
      <SettingsHeading title="AI providers" scope="Workshop">
        Set up for the whole server · every profile uses these connections.
      </SettingsHeading>
      {result === null ? (
        <p className="quiet" role="status">
          Loading AI providers…
        </p>
      ) : result.ok ? (
        <ProviderSettings initial={result.data} />
      ) : result.status === 401 ? (
        <SignedOut />
      ) : (
        <div className="ai-panel">
          <Banner>{result.error}</Banner>
          <Button type="button" variant="secondary" onClick={retry}>
            Retry
          </Button>
        </div>
      )}
    </section>
  );
}

/** In a workshop open without sign-in, only a profile sets up providers; the rest of Settings stays usable. */
function SignedOut() {
  return (
    <div className="ai-panel">
      <p>Sign in with your profile to connect AI providers for the workshop.</p>
      <div className="actions">
        <Button type="button" variant="secondary" onClick={signInToSettings}>
          Sign in
        </Button>
      </div>
    </div>
  );
}

function ProviderSettings({ initial }: { initial: Providers }) {
  const editor = useProviders(initial);
  const { view, show, connect, pending, error } = editor;
  const list = () => show({ at: "list" });
  switch (view.at) {
    case "choose":
      return (
        <ChooseKind
          connected={editor.saved.providers}
          onChoose={(kind) => show({ at: "form", kind })}
          onCancel={list}
        />
      );
    case "form":
      return (
        <ConnectForm
          key={`${view.kind}:${view.editing?.id ?? "new"}`}
          kind={view.kind}
          editing={view.editing}
          initial={view.draft}
          pending={pending}
          error={error}
          onConnect={(draft) => void connect(view.kind, draft, view.editing)}
          onEdit={editor.edited}
          onStop={editor.stop}
          onBack={() =>
            view.editing ? show({ at: "provider", provider: view.editing, checked: false }) : show({ at: "choose" })
          }
        />
      );
    case "confirm":
      if (pending)
        return <Connecting label={kindLabel[view.kind]} editing={view.editing !== undefined} onStop={editor.stop} />;
      return (
        <ConfirmHost
          address={view.draft.address.trim()}
          onConfirm={() => void connect(view.kind, view.draft, view.editing, true)}
          onCancel={() => show({ at: "form", kind: view.kind, editing: view.editing, draft: view.draft })}
        />
      );
    case "provider":
      return <ProviderDetails view={view} editor={editor} />;
    default:
      return (
        <ProviderList
          providers={editor.saved}
          stale={editor.stale ? (error ?? staleList) : null}
          busy={pending}
          onRetry={() => void editor.retry()}
          onOpen={(provider) => show({ at: "provider", provider, checked: false })}
          onAdd={() => void editor.choose()}
        />
      );
  }
}

const staleList = "This list may be out of date: a stopped check could not be followed by reading it again.";

function ProviderList({
  providers: { providers, keeps_keys },
  stale,
  busy,
  onRetry,
  onOpen,
  onAdd,
}: {
  providers: Providers;
  /** Why the list may be out of date, if it may. */
  stale: string | null;
  busy: boolean;
  onRetry: () => void;
  onOpen: (provider: Provider) => void;
  onAdd: () => void;
}) {
  return (
    <div className="ai-panel">
      {stale ? <StaleList why={stale} busy={busy} onRetry={onRetry} /> : null}
      <Connections providers={providers} busy={busy} onOpen={onOpen} />
      {keeps_keys ? null : (
        <p className="ai-warning">
          This server has no settings key, so it cannot keep a provider key. Its log says how to set one.
        </p>
      )}
      <div className="actions">
        <Button type="button" disabled={busy} onClick={onAdd}>
          Add a provider
        </Button>
      </div>
    </div>
  );
}

function StaleList({ why, busy, onRetry }: { why: string; busy: boolean; onRetry: () => void }) {
  return (
    <>
      <Banner>{why}</Banner>
      <Button type="button" variant="secondary" disabled={busy} onClick={onRetry}>
        Read again
      </Button>
    </>
  );
}

function Connections({
  providers,
  busy,
  onOpen,
}: {
  providers: Provider[];
  busy: boolean;
  onOpen: (provider: Provider) => void;
}) {
  if (providers.length === 0) return <p>No AI provider is connected. Invoice import can read with one once it is.</p>;
  return (
    <ul className="ai-list" aria-label="Connected providers">
      {providers.map((provider) => (
        <li key={provider.id}>
          <button type="button" className="ai-row" disabled={busy} onClick={() => onOpen(provider)}>
            <span>{providerName(provider)}</span>
            <span className="quiet">{provider.has_key ? "Key saved" : "No key"}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

const kinds: { kind: Kind; detail: string }[] = [
  { kind: "anthropic", detail: "Native API · HTTPS · API key" },
  { kind: "openai", detail: "Native API · HTTPS · API key" },
  { kind: "gemini", detail: "Native API · HTTPS · API key" },
  { kind: "xai", detail: "Native API · HTTPS · API key" },
  { kind: "openai_compatible", detail: "Ollama, LM Studio, vLLM or OpenRouter · Address and optional key" },
];

/** Whether `kind` is a native provider already connected: one has no address, so it is connected only once. */
function taken(kind: Kind, connected: Provider[]) {
  return kind !== "openai_compatible" && connected.some((provider) => provider.kind === kind);
}

function ChooseKind({
  connected,
  onChoose,
  onCancel,
}: {
  connected: Provider[];
  onChoose: (kind: Kind) => void;
  onCancel: () => void;
}) {
  return (
    <div className="ai-panel">
      <h3>Choose a provider</h3>
      <ul className="ai-list" aria-label="Provider kinds">
        {kinds.map(({ kind, detail }) => (
          <li key={kind}>
            <KindRow kind={kind} detail={detail} taken={taken(kind, connected)} onChoose={onChoose} />
          </li>
        ))}
      </ul>
      <div className="actions">
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </div>
  );
}

function KindRow({
  kind,
  detail,
  taken,
  onChoose,
}: {
  kind: Kind;
  detail: string;
  taken: boolean;
  onChoose: (kind: Kind) => void;
}) {
  return (
    <button type="button" className="ai-row" disabled={taken} onClick={() => onChoose(kind)}>
      <span>{kindLabel[kind]}</span>
      <span className="quiet">{taken ? "Already connected" : detail}</span>
    </button>
  );
}
