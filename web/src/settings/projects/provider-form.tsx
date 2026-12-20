import { useState } from "react";
import type { DiscoverSettings, SearchProviderInfo } from "../../projects/data/api";
import { Banner, Button, Field, Select } from "../../ui";
import { SavedSecret } from "../saved-connection";
import { type ProviderKeyMode, type ProviderSubmission, providerDraft } from "./provider-draft";
import { isProviderFormAction, type useEditor } from "./use-editor";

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
  const { choice, keyMode, submit: ready } = providerDraft(settings, selected, key, replacing);
  const { busy, operation } = editor;
  const submission = busy ? undefined : ready;
  const enteringKeyFor = keyMode === "saved" ? undefined : choice;

  function changeKey(value: string) {
    setKey(value);
    editor.clear();
  }

  return (
    <form
      className="discover-provider-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (submission) submit(submission);
      }}
    >
      <ProviderPicker
        providers={settings.providers}
        value={choice?.id}
        busy={busy}
        editing={editing}
        choose={(provider) => {
          setSelected(provider);
          setReplacing(false);
          changeKey("");
        }}
      />
      {choice && (
        <ProviderKeyControl
          choice={choice}
          mode={keyMode}
          disabled={busy || !settings.credentials_available}
          value={key}
          change={changeKey}
          toggle={() => {
            setReplacing((active) => !active);
            changeKey("");
          }}
        />
      )}
      {enteringKeyFor && <ProviderDisclosure choice={enteringKeyFor} />}
      <ProviderFormNotice feedback={editor.feedback} />
      <ProviderFormActions
        cancel={editing ? cancel : undefined}
        busy={busy}
        checking={isProviderFormAction(operation)}
        canSubmit={Boolean(submission)}
        linksFor={enteringKeyFor}
      />
    </form>
  );
}

function ProviderFormActions({
  cancel,
  busy,
  checking,
  canSubmit,
  linksFor,
}: {
  cancel?: () => void;
  busy: boolean;
  checking: boolean;
  canSubmit: boolean;
  linksFor?: SearchProviderInfo;
}) {
  return (
    <>
      <div className="discover-settings-actions">
        {cancel ? (
          <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
            Cancel
          </Button>
        ) : null}
        <Button type="submit" disabled={!canSubmit}>
          {checking ? "Checking…" : "Test and save"}
        </Button>
      </div>
      {linksFor && <ProviderLinks choice={linksFor} />}
    </>
  );
}

function ProviderFormNotice({ feedback }: Pick<ReturnType<typeof useEditor>, "feedback">) {
  if (!feedback || !isProviderFormAction(feedback.action)) return null;
  if (feedback.kind === "error" || feedback.kind === "rate-limited") return <Banner>{feedback.message}</Banner>;
  return null;
}

function ProviderPicker({
  providers,
  value = "",
  busy,
  editing,
  choose,
}: {
  providers: SearchProviderInfo[];
  value?: string;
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
  mode,
  disabled,
  value,
  change,
  toggle,
}: {
  choice: SearchProviderInfo;
  mode: ProviderKeyMode;
  disabled: boolean;
  value: string;
  change: (value: string) => void;
  toggle: () => void;
}) {
  const keepSaved = mode === "saved";
  const replacing = mode === "replace";
  return (
    <>
      {!keepSaved && (
        <Field
          label="Web search API key"
          type="password"
          autoComplete="off"
          autoFocus={replacing}
          placeholder={`Paste your ${choice.name} API key`}
          disabled={disabled}
          value={value}
          onChange={(event) => change(event.target.value)}
        />
      )}
      {mode !== "new" && (
        <div className={keepSaved ? "discover-provider-secret" : undefined}>
          {keepSaved && <span className="saved-connection-label">API key</span>}
          <SavedSecret kind="key" replacing={replacing} disabled={disabled} onToggle={toggle} />
        </div>
      )}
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
