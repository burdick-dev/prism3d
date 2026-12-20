import { useState } from "react";
import type { DiscoverSettings, SearchProviderInfo } from "../../projects/data/api";
import { Banner, Button, Field, Select } from "../../ui";
import { SavedSecret } from "../saved-connection";
import { type ProviderSubmission, providerDraft } from "./provider-draft";
import type { useEditor } from "./use-editor";

export function ProviderForm({
  settings,
  editor,
  editing,
  submit,
  cancel,
}: {
  settings: DiscoverSettings;
  editor: ReturnType<typeof useEditor>;
  editing: boolean;
  submit: (draft: ProviderSubmission) => void;
  cancel: () => void;
}) {
  const [selected, setSelected] = useState<string>();
  const [key, setKey] = useState("");
  const [replacing, setReplacing] = useState(false);
  const draft = providerDraft(settings, selected, key, replacing);
  const { busy, feedback, operation } = editor;
  const checking = operation === "test_provider" || operation === "save_provider";
  const error =
    feedback?.kind === "error" && (feedback.action === "save_provider" || feedback.action === "test_provider");

  return (
    <form
      className="discover-provider-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (!busy && draft.submit) submit(draft.submit);
      }}
    >
      <ProviderPicker
        providers={settings.providers}
        value={draft.choice?.id ?? ""}
        busy={busy}
        editing={editing}
        choose={(provider) => {
          setSelected(provider);
          setReplacing(false);
          setKey("");
          editor.clear();
        }}
      />
      {draft.choice ? (
        <ProviderKeyControl
          choice={draft.choice}
          showKey={draft.showKey}
          sameProvider={draft.sameProvider}
          replacing={replacing}
          disabled={busy || !settings.credentials_available}
          value={key}
          change={(value) => {
            setKey(value);
            editor.clear();
          }}
          toggle={() => {
            setReplacing(!replacing);
            setKey("");
            editor.clear();
          }}
        />
      ) : null}
      {draft.choice && draft.showKey ? <ProviderDisclosure choice={draft.choice} /> : null}
      {error ? <Banner>{feedback.message}</Banner> : null}
      <div className="discover-settings-actions">
        {editing ? (
          <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
            Cancel
          </Button>
        ) : null}
        <Button type="submit" disabled={busy || !draft.submit}>
          {checking ? "Checking…" : "Test and save"}
        </Button>
      </div>
      {draft.choice && draft.showKey ? <ProviderLinks choice={draft.choice} /> : null}
    </form>
  );
}

function ProviderPicker({
  providers,
  value,
  busy,
  editing,
  choose,
}: {
  providers: SearchProviderInfo[];
  value: string;
  busy: boolean;
  editing: boolean;
  choose: (provider: string) => void;
}) {
  return (
    <Select
      label="Provider"
      value={value}
      disabled={busy || providers.length === 0}
      autoFocus={editing}
      onChange={(event) => choose(event.target.value)}
    >
      {!value ? (
        <option value="" disabled>
          No provider selected
        </option>
      ) : null}
      {providers.map(({ id, name }) => (
        <option key={id} value={id}>
          {name}
        </option>
      ))}
    </Select>
  );
}

function ProviderKeyControl({
  choice,
  showKey,
  sameProvider,
  replacing,
  disabled,
  value,
  change,
  toggle,
}: {
  choice: SearchProviderInfo;
  showKey: boolean;
  sameProvider: boolean;
  replacing: boolean;
  disabled: boolean;
  value: string;
  change: (value: string) => void;
  toggle: () => void;
}) {
  return (
    <>
      {showKey ? (
        <Field
          label="Web search API key"
          type="password"
          autoComplete="off"
          autoFocus={sameProvider && replacing}
          placeholder={`Paste your ${choice.name} API key`}
          disabled={disabled}
          value={value}
          onChange={(event) => change(event.target.value)}
        />
      ) : null}
      {sameProvider ? (
        <div className={replacing ? undefined : "discover-provider-secret"}>
          {replacing ? null : <span className="saved-connection-label">API key</span>}
          <SavedSecret kind="key" replacing={replacing} disabled={disabled} onToggle={toggle} />
        </div>
      ) : null}
    </>
  );
}

function ProviderDisclosure({ choice }: { choice: SearchProviderInfo }) {
  return (
    <p className="discover-provider-disclosure">Once saved, Discover sends your search queries to {choice.name}.</p>
  );
}

function ProviderLinks({ choice }: { choice: SearchProviderInfo }) {
  return (
    <div className="discover-settings-actions discover-provider-help">
      <a href={choice.key_url} target="_blank" rel="noreferrer">
        Get an API key
      </a>
      <a href={choice.terms_url} target="_blank" rel="noreferrer">
        Terms
      </a>
    </div>
  );
}
