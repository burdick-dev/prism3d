import { useState } from "react";
import { Banner, Button, Field } from "../../ui";
import { type Kind, kindLabel, type Provider } from "./api";
import type { Draft } from "./use-providers";

/** Common OpenAI-compatible servers, as a start for the address. */
const examples = [
  { name: "Ollama", address: "http://ollama:11434/v1" },
  { name: "LM Studio", address: "http://studio.local:1234/v1" },
  { name: "vLLM", address: "https://vllm.local:8443/v1" },
  { name: "OpenRouter", address: "https://openrouter.ai/api/v1" },
];

type Props = {
  kind: Kind;
  editing?: Provider;
  initial?: Draft;
  pending: boolean;
  error: string | null;
  onConnect: (draft: Draft) => void;
  onEdit: () => void;
  onStop: () => void;
  onBack: () => void;
};

/** Connecting a provider, or changing one: Prism3D checks it and saves it only if the check works. */
export function ConnectForm({ kind, editing, initial, pending, error, onConnect, onEdit, onStop, onBack }: Props) {
  const [draft, setDraft] = useState<Draft>(initial ?? { address: editing?.address ?? "", key: "" });
  const change = (next: Partial<Draft>) => {
    setDraft({ ...draft, ...next });
    onEdit();
  };
  const label = kindLabel[kind];
  const compatible = kind === "openai_compatible";
  if (pending) return <Connecting label={label} editing={editing !== undefined} onStop={onStop} />;

  return (
    <form
      className="ai-panel"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        onConnect(draft);
      }}
    >
      <h3>
        {editing ? `Edit ${label} connection` : compatible ? "Connect to a compatible server" : `Connect to ${label}`}
      </h3>
      <p className="quiet">Server connection · every profile can use it</p>
      <p>
        {editing
          ? "The provider kind cannot be changed. Leave the key empty to keep the saved key. A new address drops it."
          : "Prism3D checks the connection and saves the provider only if the check works. The key is never shown again."}
      </p>
      {compatible ? (
        <>
          <fieldset className="ai-examples">
            <legend>Common servers</legend>
            {examples.map(({ name, address }) => (
              <button key={name} type="button" className="ai-row" onClick={() => change({ address })}>
                <span>{name}</span>
                <span className="quiet">{address}</span>
              </button>
            ))}
          </fieldset>
          <Field
            label="Address"
            type="url"
            value={draft.address}
            placeholder="http://ollama:11434/v1"
            autoComplete="off"
            onChange={(event) => change({ address: event.target.value })}
          />
        </>
      ) : null}
      <Field
        label={compatible ? "API key (optional)" : "API key"}
        type="password"
        value={draft.key}
        autoComplete="new-password"
        hint={keyHint(compatible, editing)}
        onChange={(event) => change({ key: event.target.value })}
      />
      {error ? <Banner>{error}</Banner> : null}
      <div className="actions">
        <Button type="submit">{editing ? "Check and save" : "Connect"}</Button>
        <Button type="button" variant="secondary" onClick={onBack}>
          {editing ? "Cancel" : "Change provider"}
        </Button>
      </div>
    </form>
  );
}

function keyHint(compatible: boolean, editing?: Provider) {
  if (editing?.has_key) return "Leave empty to keep the saved key.";
  return compatible ? "Leave empty if this server has no key." : undefined;
}

export function Connecting({ label, editing, onStop }: { label: string; editing: boolean; onStop: () => void }) {
  return (
    <div className="ai-panel">
      <h3>{`Connecting to ${label}…`}</h3>
      <p role="status">
        {editing
          ? "Prism3D is checking the connection. The working connection is left as it is unless the check works."
          : "Prism3D is checking the connection with the key you entered. Nothing is saved yet."}
      </p>
      <div className="actions">
        <Button type="button" variant="secondary" onClick={onStop}>
          Cancel
        </Button>
      </div>
    </div>
  );
}

/** A host on the person's network is contacted only once they allow it. */
export function ConfirmHost({
  address,
  onConfirm,
  onCancel,
}: {
  address: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="ai-panel">
      <h3>Allow this address?</h3>
      <p className="ai-address">{address}</p>
      <p className="quiet">Server connection · every profile can use it</p>
      <p className="ai-warning">
        Only allow a host you control. HTTP is unencrypted and only permitted for a confirmed private address.
      </p>
      <div className="actions">
        <Button type="button" onClick={onConfirm}>
          Confirm host & connect
        </Button>
        <Button type="button" variant="secondary" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
