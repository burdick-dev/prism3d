import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Button } from "../../ui";
import { kindLabel, type Provider, providerName } from "./api";
import type { useProviders, View } from "./use-providers";

type Props = {
  view: Extract<View, { at: "provider" }>;
  editor: ReturnType<typeof useProviders>;
};

/** One saved connection: what is kept, and the ways to change or remove it. */
export function ProviderDetails({ view: { provider, checked }, editor }: Props) {
  const [removing, setRemoving] = useState(false);
  const { show, pending, edited } = editor;

  return (
    <div className="ai-panel">
      <h3>{providerName(provider)}</h3>
      <p className="quiet">Server connection · every profile can use it</p>
      <Kept provider={provider} checked={checked} />
      <p>
        This connects the provider only. Each person chooses their own models in Settings → Filament. Removing a
        provider removes it for every profile.
      </p>
      <div className="actions">
        <Button type="button" onClick={() => show({ at: "list" })}>
          Done
        </Button>
        <Button
          type="button"
          variant="secondary"
          onClick={() => show({ at: "form", kind: provider.kind, editing: provider })}
        >
          Edit connection
        </Button>
        <Button
          type="button"
          variant="secondary"
          onClick={() => {
            edited();
            setRemoving(true);
          }}
        >
          Remove provider
        </Button>
      </div>
      {removing ? (
        <RemoveDialog provider={provider} editor={editor} onCancel={() => pending || setRemoving(false)} />
      ) : null}
    </div>
  );
}

/** What is saved for the connection, and whether it was just checked. */
function Kept({ provider, checked }: { provider: Provider; checked: boolean }) {
  return (
    <dl className="ai-details">
      <dt>Key</dt>
      <dd>{provider.has_key ? "Key saved · not shown again" : "No key"}</dd>
      {checked ? (
        <>
          <dt>Check</dt>
          <dd role="status">Saved after a successful check</dd>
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
      Every profile stops using this connection, and its saved key is deleted. Model choices that use it are kept and
      marked unavailable until it is connected again.
    </ConfirmDialog>
  );
}
