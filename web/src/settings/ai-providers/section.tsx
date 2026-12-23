import { useEffect, useRef } from "react";
import { Banner, Button } from "../../ui";
import { SettingsHeading } from "../heading";
import { useResource } from "../home-assistant/use-resource";
import { focusSettingsTarget } from "../location";
import { signInToSettings } from "../paths";
import { kindLabel, type Provider, type Providers, providerName, readProviders, settingsKeyHelp } from "./api";
import { ChatgptSignIn } from "./chatgpt";
import { ChooseKind } from "./choose-kind";
import { ConfirmHost, ConnectForm, Connecting } from "./connect-form";
import { ProviderDetails } from "./provider";
import { useProviders } from "./use-providers";
import "./ai-providers.css";

export function AiProviders({ targeted = false }: { targeted?: boolean }) {
  const { result, retry } = useResource(readProviders);
  const card = useRef<HTMLElement>(null);
  useEffect(() => {
    if (targeted && card.current) return focusSettingsTarget(card.current, "start");
    return undefined;
  }, [targeted]);
  return (
    <section ref={card} id="ai-providers" tabIndex={-1} className="settings-card ai-settings" aria-label="AI providers">
      <SettingsHeading title="AI providers" scope="Your profile">
        Private to your profile · only you use these. A shared local service is marked.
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
      <p>Sign in with your profile to connect your AI providers.</p>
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
  const { view, show, connect, pending, error, errorCode } = editor;
  const list = () => show({ at: "list" });
  switch (view.at) {
    case "choose":
      return (
        <ChooseKind
          connected={editor.saved.providers}
          onChoose={(kind) => show(kind === "chatgpt" ? { at: "chatgpt" } : { at: "form", kind })}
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
          errorCode={errorCode}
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
          shared={!view.draft.key.trim() && (view.editing?.shared ?? true)}
          onConfirm={() => void connect(view.kind, view.draft, view.editing, true)}
          onCancel={() => show({ at: "form", kind: view.kind, editing: view.editing, draft: view.draft })}
        />
      );
    case "chatgpt":
      return (
        <ChatgptSignIn
          replacing={view.replacing}
          error={error}
          onSignedIn={(provider) => editor.signedIn(provider, view.replacing)}
          onSettled={(why) => editor.settledSignIn(view.replacing, why)}
          onBack={() =>
            view.replacing ? show({ at: "provider", provider: view.replacing, checked: false }) : show({ at: "choose" })
          }
        />
      );
    case "provider":
      return <ProviderDetails view={view} editor={editor} />;
    default:
      return (
        <ProviderList
          providers={editor.saved}
          stale={editor.stale ? { why: error ?? staleList, code: errorCode ?? "list_stale" } : null}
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
  stale: { why: string; code: string } | null;
  busy: boolean;
  onRetry: () => void;
  onOpen: (provider: Provider) => void;
  onAdd: () => void;
}) {
  return (
    <div className="ai-panel">
      {stale ? <StaleList {...stale} busy={busy} onRetry={onRetry} /> : null}
      <Connections providers={providers} busy={busy} onOpen={onOpen} />
      {keeps_keys ? null : (
        <p className="ai-warning" data-warning="no_settings_key">
          {settingsKeyHelp}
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

function StaleList(props: { why: string; code: string; busy: boolean; onRetry: () => void }) {
  const { why, code, busy, onRetry } = props;
  return (
    <>
      <Banner code={code}>{why}</Banner>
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
          <button
            type="button"
            className="ai-row"
            data-saved={saved(provider).kept}
            disabled={busy}
            onClick={() => onOpen(provider)}
          >
            <span>{providerName(provider)}</span>
            <span className="quiet">{saved(provider).says}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** What a list row says is saved: ChatGPT's sign-in, or a key; and a shared local service is marked. */
function saved(provider: Provider) {
  if (provider.shared) return { kept: "shared", says: "Shared local service · No key · Everyone can use it" };
  if (provider.kind === "chatgpt") return { kept: "sign_in", says: "Signed in" };
  return provider.has_key ? { kept: "key", says: "Key saved" } : { kept: "none", says: "No key" };
}
