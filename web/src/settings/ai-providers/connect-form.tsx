import { useState } from "react";
import { useAccess } from "../../access";
import { Banner, Button, Field } from "../../ui";
import { audience, type Kind, kindLabel, type Provider } from "./api";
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
  editing?: Provider | undefined;
  initial?: Draft | undefined;
  pending: boolean;
  error: string | null;
  errorCode?: string | undefined;
  onConnect: (draft: Draft) => void;
  onEdit: () => void;
  onStop: () => void;
  onBack: () => void;
};

/** The form's words: connecting a provider, or changing one. */
function wording(kind: Kind, editing?: Provider) {
  const label = kindLabel[kind];
  if (editing) {
    return {
      heading: `Edit ${label} connection`,
      intro: "The provider kind cannot be changed. Leave the key empty to keep the saved key. A new address drops it.",
      submit: "Check and save",
      back: "Cancel",
    };
  }
  return {
    heading: kind === "openai_compatible" ? "Connect to a compatible server" : `Connect to ${label}`,
    intro:
      "The connection is checked, and the provider is saved only if the check works. The key is never shown again.",
    submit: "Connect",
    back: "Change provider",
  };
}

/** Connecting a provider, or changing one: Prism3D checks it and saves it only if the check works. */
export function ConnectForm(props: Props) {
  const { kind, editing, initial, pending, error, errorCode, onConnect, onEdit, onStop, onBack } = props;
  const personal = useAccess().role !== "admin";
  const [draft, setDraft] = useState<Draft>(initial ?? { address: editing?.address ?? "", key: "" });
  const change = (next: Partial<Draft>) => {
    setDraft({ ...draft, ...next });
    onEdit();
  };
  if (pending) return <Connecting label={kindLabel[kind]} editing={editing !== undefined} onStop={onStop} />;
  const words = wording(kind, editing);

  return (
    <form
      className="ai-panel"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        onConnect(draft);
      }}
    >
      <h3>{words.heading}</h3>
      <p className="quiet">{personal ? audience(false) : whose(kind, editing)}</p>
      <p>{words.intro}</p>
      <ConnectionFields kind={kind} editing={editing} draft={draft} change={change} />
      {error ? <Banner code={errorCode}>{error}</Banner> : null}
      <div className="actions">
        <Button type="submit">{words.submit}</Button>
        <Button type="button" variant="secondary" onClick={onBack}>
          {words.back}
        </Button>
      </div>
    </form>
  );
}

type Fields = { kind: Kind; editing?: Provider | undefined; draft: Draft; change: (next: Partial<Draft>) => void };

/** The address, for an OpenAI-compatible server, and the key. */
function ConnectionFields({ kind, editing, draft, change }: Fields) {
  const compatible = kind === "openai_compatible";
  const personal = useAccess().role !== "admin" && compatible && !editing?.has_key;
  return (
    <>
      {compatible ? <AddressFields address={draft.address} change={change} /> : null}
      <Field
        label={compatible ? "API key (optional)" : "API key"}
        type="password"
        value={draft.key}
        autoComplete="new-password"
        hint={
          personal
            ? "Public servers can be keyless. Only Admins can add a shared local service without a key."
            : keyHint(compatible, editing)
        }
        onChange={(event) => change({ key: event.target.value })}
      />
    </>
  );
}

function AddressFields({ address, change }: { address: string; change: Fields["change"] }) {
  return (
    <>
      <fieldset className="ai-examples">
        <legend>Common servers</legend>
        {examples.map((example) => (
          <button
            key={example.name}
            type="button"
            className="ai-row"
            onClick={() => change({ address: example.address })}
          >
            <span>{example.name}</span>
            <span className="quiet">{example.address}</span>
          </button>
        ))}
      </fieldset>
      <Field
        label="Address"
        type="url"
        value={address}
        placeholder="http://ollama:11434/v1"
        autoComplete="off"
        onChange={(event) => change({ address: event.target.value })}
      />
    </>
  );
}

/** Who can use the connection: as it is when editing, and for a new compatible server, as its key will decide. */
function whose(kind: Kind, editing?: Provider) {
  if (editing) return audience(editing.shared);
  if (kind !== "openai_compatible") return audience(false);
  return "Your profile · or the workshop’s, for a local service with no key";
}

function keyHint(compatible: boolean, editing?: Provider) {
  if (editing?.has_key) return "Leave empty to keep the saved key.";
  if (!compatible) return undefined;
  return "Leave empty if this server has no key. A local service with no key is shared with the workshop; you confirm that on the next step.";
}

export function Connecting({ label, editing, onStop }: { label: string; editing: boolean; onStop: () => void }) {
  return (
    <div className="ai-panel">
      <h3>{`Connecting to ${label}…`}</h3>
      <p role="status" data-state={editing ? "checking_change" : "checking_new"}>
        {editing
          ? "Checking the connection. The working connection is left as it is unless the check works."
          : "Checking the connection. Nothing is saved yet."}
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
  shared,
  onConfirm,
  onCancel,
}: {
  address: string;
  /** Whether confirming adds a local service with no key, which the workshop shares. */
  shared: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  // Only the service can classify a host as private. Do not guess from
  // the address before it has asked for local-network confirmation.
  const admin = useAccess().role === "admin";
  if (shared && !admin) {
    return (
      <div className="ai-panel">
        <p className="ai-eyebrow">Private network / Admin only</p>
        <h3>Ask an Admin to add this</h3>
        <p className="ai-address">{address}</p>
        <p className="quiet">Shared local service · set up by an Admin</p>
        <p className="ai-warning">
          A local service with no key is shared with everyone in the workshop, so only an Admin can add it. Once an
          Admin has, you can choose its models like anyone else. A service that needs a key stays private to your
          profile, and you can connect that yourself.
        </p>
        <div className="actions">
          <Button type="button" variant="secondary" onClick={onCancel}>
            Cancel
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="ai-panel">
      <h3>Allow this address?</h3>
      <p className="ai-address">{address}</p>
      <p className="quiet">{audience(shared)}</p>
      <div className="ai-warning">
        <p>Only allow a host you control. HTTP is unencrypted and only permitted for a confirmed private address.</p>
        {shared ? (
          <p>
            Confirming adds this as a shared local service: everyone in the workshop can choose its models. Only an
            Admin can add or remove it. A service that needs a key is never shared and stays private to your profile.
          </p>
        ) : null}
      </div>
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
