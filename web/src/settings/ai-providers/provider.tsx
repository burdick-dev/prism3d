import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import { kindLabel, learnMore, manageUsage, type Provider, providerName } from "./api";
import { PlanNotice } from "./plan-notice";
import type { useProviders, View } from "./use-providers";

type Props = {
  view: Extract<View, { at: "provider" }>;
  editor: ReturnType<typeof useProviders>;
};

/** One saved connection: what is kept, and the ways to change or remove it. */
export function ProviderDetails({ view: { provider, checked, notice }, editor }: Props) {
  const [removing, setRemoving] = useState(false);
  const kept = keeping(provider);

  return (
    <div className="ai-panel">
      <h3>{providerName(provider)}</h3>
      <p className="quiet">Server connection · every profile can use it</p>
      {editor.error && !removing ? <Banner>{editor.error}</Banner> : null}
      <Kept kept={kept} checked={checked} />
      {kept.links ? <UsageLinks /> : null}
      <p>
        This connects the provider only. Each person chooses their own models in Settings → Filament.{kept.replaces}{" "}
        Removing a provider removes it for every profile.
      </p>
      <Actions kept={kept} editor={editor} onRemove={() => setRemoving(true)} />
      {removing ? (
        <RemoveDialog provider={provider} editor={editor} onCancel={() => editor.pending || setRemoving(false)} />
      ) : null}
      {notice ? <PlanNotice onDone={() => editor.show({ at: "provider", provider, checked })} /> : null}
    </div>
  );
}

/** Done, the way to change the connection, and Remove provider. */
function Actions({
  kept,
  editor: { show, edited },
  onRemove,
}: {
  kept: ReturnType<typeof keeping>;
  editor: Props["editor"];
  onRemove: () => void;
}) {
  return (
    <div className="actions">
      <Button type="button" onClick={() => show({ at: "list" })}>
        Done
      </Button>
      <Button type="button" variant="secondary" onClick={() => show(kept.changing)}>
        {kept.change}
      </Button>
      <Button
        type="button"
        variant="secondary"
        onClick={() => {
          edited();
          onRemove();
        }}
      >
        Remove provider
      </Button>
    </div>
  );
}

/** Where the person sees and limits Prism3D's share of their plan, and OpenAI's help. */
function UsageLinks() {
  return (
    <p className="ai-links">
      <a href={manageUsage} target="_blank" rel="noreferrer">
        Manage usage ↗
      </a>
      <a href={learnMore} target="_blank" rel="noreferrer">
        Learn more ↗
      </a>
    </p>
  );
}

/** How a connection is kept and changed: ChatGPT by its sign-in, any other provider by its key. */
function keeping(provider: Provider) {
  if (provider.kind === "chatgpt") {
    return {
      what: "Sign-in",
      saved: "Signed in · not shown again",
      checked: "Saved after a successful sign-in",
      change: "Sign in again",
      changing: { at: "chatgpt", replacing: provider } as View,
      replaces: " Sign in again replaces the saved sign-in only once the new one completes.",
      links: true,
    };
  }
  return {
    what: "Key",
    saved: provider.has_key ? "Key saved · not shown again" : "No key",
    checked: "Saved after a successful check",
    change: "Edit connection",
    changing: { at: "form", kind: provider.kind, editing: provider } as View,
    replaces: "",
    links: false,
  };
}

/** What is saved for the connection, and whether it was just checked. */
function Kept({ kept, checked }: { kept: ReturnType<typeof keeping>; checked: boolean }) {
  return (
    <dl className="ai-details">
      <dt>{kept.what}</dt>
      <dd>{kept.saved}</dd>
      {checked ? (
        <>
          <dt>Check</dt>
          <dd role="status">{kept.checked}</dd>
        </>
      ) : null}
    </dl>
  );
}

/** Asks before removing a connection every profile uses. */
function RemoveDialog({
  provider,
  editor: { remove, pending, error },
  onCancel,
}: {
  provider: Provider;
  editor: Props["editor"];
  onCancel: () => void;
}) {
  return (
    <ConfirmDialog
      title={`Remove ${kindLabel[provider.kind]}?`}
      confirm="Remove provider"
      busyConfirm="Removing…"
      notice={error}
      busy={pending}
      onCancel={onCancel}
      onConfirm={() => void remove(provider)}
    >
      Every profile stops using this connection, and its saved {provider.kind === "chatgpt" ? "sign-in" : "key"} is
      deleted. Model choices that use it are kept and marked unavailable until it is connected again.
    </ConfirmDialog>
  );
}
