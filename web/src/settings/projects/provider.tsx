import { type FormEvent, useId, useState } from "react";
import type { DiscoverSettings, SearchProviderInfo, SettingsAction } from "../../projects/data/api";
import { Banner, Button, Field, Select } from "../../ui";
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
  const { choice, reuse, save, test } = providerDraft(settings, selected, key);

  async function apply(action: SettingsAction) {
    if (!(await editor.save(action))) return;
    setSelected(undefined);
    setKey("");
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (save) void apply(save);
  }

  return (
    <form className="discover-settings-form" onSubmit={submit}>
      <header>
        <h3>Search provider</h3>
        <p>Choose how Discover searches the web for your profile.</p>
      </header>
      <CredentialNotice settings={settings} />
      <Select
        label="Provider"
        value={choice?.id ?? ""}
        disabled={editor.busy || settings.providers.length === 0}
        onChange={(event) => {
          setSelected(event.target.value);
          setKey("");
          editor.clear();
        }}
      >
        {!choice ? (
          <option value="" disabled>
            Disabled
          </option>
        ) : null}
        {settings.providers.map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </Select>
      {choice ? (
        <ProviderKey
          choice={choice}
          reuse={reuse}
          disabled={editor.busy || !settings.credentials_available}
          value={key}
          change={(value) => {
            setKey(value);
            editor.clear();
          }}
        />
      ) : null}
      <div className="discover-settings-actions">
        {choice ? (
          <Button
            type="button"
            variant="secondary"
            disabled={!test || editor.busy}
            onClick={() => {
              if (test) void editor.test(test.provider, test.key);
            }}
          >
            Test connection
          </Button>
        ) : null}
        <Button type="submit" disabled={!save || editor.busy}>
          Save settings
        </Button>
      </div>
      {settings.has_api_key ? (
        <RemoveKey busy={editor.busy} remove={() => void apply({ action: "remove_provider" })} />
      ) : null}
    </form>
  );
}

function CredentialNotice({ settings }: { settings: DiscoverSettings }) {
  if (settings.key_needs_replacement) return <Banner>Your saved API key needs to be replaced.</Banner>;
  if (!settings.providers.length) return <p>No web search providers are available.</p>;
  if (!settings.credentials_available) return <p>This server cannot use search credentials.</p>;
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
