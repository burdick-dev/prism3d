import { type FormEvent, useId, useState } from "react";
import type { DiscoverSettings, SearchProviderInfo, SettingsAction } from "../../projects/data/api";
import { Banner, Button, Field, Select } from "../../ui";
import { ScopeBadge } from "../heading";
import { providerDraft } from "./provider-draft";
import type { useEditor } from "./use-editor";

export function SearchProvider({
  settings,
  editor,
}: {
  settings: DiscoverSettings;
  editor: ReturnType<typeof useEditor>;
}) {
  const [selected, setSelected] = useState<string>();
  const [key, setKey] = useState("");
  const draft = providerDraft(settings, selected, key);

  async function apply(action: SettingsAction) {
    if (!(await editor.save(action))) return;
    setSelected(undefined);
    setKey("");
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (draft.save) void apply(draft.save);
  }

  return (
    <form className="discover-settings-form" onSubmit={submit}>
      <header>
        <div className="settings-heading-row">
          <h3>Discover search</h3>
          <ScopeBadge scope="Your profile" />
        </div>
        <p>Choose how Discover searches the web for your profile.</p>
      </header>
      <CredentialNotice settings={settings} />
      <ProviderPicker
        choice={draft.choice}
        providers={settings.providers}
        busy={editor.busy}
        choose={(provider) => {
          setSelected(provider);
          setKey("");
          editor.clear();
        }}
      />
      <ProviderControls
        draft={draft}
        busy={editor.busy}
        keyEditable={settings.credentials_available && !editor.busy}
        keyValue={key}
        change={(value) => {
          setKey(value);
          editor.clear();
        }}
        testConnection={editor.test}
      />
      {settings.has_api_key ? (
        <RemoveKey busy={editor.busy} remove={() => void apply({ action: "remove_provider" })} />
      ) : null}
    </form>
  );
}

function ProviderPicker({
  choice,
  providers,
  busy,
  choose,
}: {
  choice?: SearchProviderInfo;
  providers: SearchProviderInfo[];
  busy: boolean;
  choose: (provider: string) => void;
}) {
  const value = choice ? choice.id : "";
  return (
    <Select
      label="Provider"
      value={value}
      disabled={busy || providers.length === 0}
      onChange={(event) => choose(event.target.value)}
    >
      {!value ? (
        <option value="" disabled>
          Disabled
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

function ProviderControls({
  draft,
  busy,
  keyEditable,
  keyValue,
  change,
  testConnection,
}: {
  draft: ReturnType<typeof providerDraft>;
  busy: boolean;
  keyEditable: boolean;
  keyValue: string;
  change: (value: string) => void;
  testConnection: ReturnType<typeof useEditor>["test"];
}) {
  const { choice, reuse } = draft;
  if (!choice) {
    return (
      <div className="discover-settings-actions">
        <Button type="submit" disabled>
          Save settings
        </Button>
      </div>
    );
  }
  const { save, test } = busy ? {} : draft;
  return (
    <>
      <ProviderKey choice={choice} reuse={reuse} disabled={!keyEditable} value={keyValue} change={change} />
      <div className="discover-settings-actions">
        <Button
          type="button"
          variant="secondary"
          disabled={!test}
          onClick={() => {
            if (test) void testConnection(test.provider, test.key);
          }}
        >
          Test connection
        </Button>
        <Button type="submit" disabled={!save}>
          Save settings
        </Button>
      </div>
    </>
  );
}

function CredentialNotice({ settings }: { settings: DiscoverSettings }) {
  if (settings.key_needs_replacement) return <Banner>Your saved API key needs to be replaced.</Banner>;
  if (!settings.providers.length) return <p>No web search providers are available.</p>;
  if (!settings.credentials_available) {
    return (
      <p>
        This server cannot use search credentials until the workshop operator sets <code>PROJECT_DISCOVER_KEY</code>.{" "}
        <a className="guide-link" href="https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md">
          Set up Projects Discover →
        </a>
      </p>
    );
  }
  return null;
}

function RemoveKey({ busy, remove }: { busy: boolean; remove: () => void }) {
  const warning = useId();
  return (
    <div className="discover-key-removal">
      <p id={warning}>Removing the key disables Discover search.</p>
      <Button type="button" variant="secondary" disabled={busy} aria-describedby={warning} onClick={remove}>
        Remove key
      </Button>
    </div>
  );
}

function ProviderKey({
  choice,
  reuse,
  disabled,
  value,
  change,
}: {
  choice: SearchProviderInfo;
  reuse: boolean;
  disabled: boolean;
  value: string;
  change: (value: string) => void;
}) {
  return (
    <>
      <div className="discover-provider-help">
        <p>If saved, Discover sends your search queries to {choice.name}.</p>
        <div className="discover-settings-actions">
          <a href={choice.key_url} target="_blank" rel="noreferrer">
            Get an API key
          </a>
          <a href={choice.terms_url} target="_blank" rel="noreferrer">
            Terms
          </a>
        </div>
      </div>
      <Field
        label="Web search API key"
        type="password"
        autoComplete="off"
        hint={reuse ? "Leave blank to keep your saved key." : "Use a key issued for the selected provider."}
        disabled={disabled}
        value={value}
        onChange={(event) => change(event.target.value)}
      />
      {reuse ? <p>Key saved</p> : null}
    </>
  );
}
