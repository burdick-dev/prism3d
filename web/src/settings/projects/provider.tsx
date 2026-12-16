import { useState } from "react";
import type { DiscoverSettings, SearchProviderInfo } from "../../projects/data/api";
import { Button, Field, Select } from "../../ui";
import { customCommunities, type useEditor } from "./use-editor";

export function SearchProvider({
  settings,
  editor,
}: {
  settings: DiscoverSettings;
  editor: ReturnType<typeof useEditor>;
}) {
  const draft = useProviderDraft(settings, editor);
  return (
    <form
      className="discover-settings-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (draft.canSave) void draft.save(draft.provider);
      }}
    >
      <header>
        <h3>Search provider</h3>
        <p>Choose how Discover searches the web for your profile.</p>
      </header>
      <Availability settings={settings} />
      <Select
        label="Provider"
        value={draft.provider ?? ""}
        disabled={editor.busy || settings.providers.length === 0}
        onChange={(event) => draft.choose(event.target.value || null)}
      >
        <option value="">Disabled</option>
        {settings.providers.map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </Select>
      {draft.choice ? (
        <>
          <ProviderHelp choice={draft.choice} />
          <Field
            label="Web search API key"
            type="password"
            autoComplete="off"
            hint={draft.reuse ? "Leave blank to keep your saved key." : "Use a key issued for the selected provider."}
            disabled={editor.busy || !settings.credentials_available}
            value={draft.key}
            onChange={(event) => draft.changeKey(event.target.value)}
          />
        </>
      ) : null}
      {draft.reuse ? <p>Key saved</p> : null}
      <div className="discover-settings-actions">
        {draft.choice ? (
          <Button type="button" variant="secondary" disabled={!draft.canTest || editor.busy} onClick={draft.test}>
            Test connection
          </Button>
        ) : null}
        <Button type="submit" disabled={!draft.canSave || editor.busy}>
          Save settings
        </Button>
        {settings.has_api_key ? (
          <Button type="button" variant="secondary" disabled={editor.busy} onClick={() => void draft.save(null)}>
            Remove key
          </Button>
        ) : null}
      </div>
    </form>
  );
}

function Availability({ settings }: { settings: DiscoverSettings }) {
  if (!settings.providers.length) return <p>No web search providers are available.</p>;
  if (!settings.credentials_available) return <p>This server cannot use search credentials.</p>;
  return null;
}

function ProviderHelp({ choice }: { choice: SearchProviderInfo }) {
  return (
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
  );
}

function useProviderDraft(settings: DiscoverSettings, editor: ReturnType<typeof useEditor>) {
  const [provider, setProvider] = useState(settings.provider);
  const [key, setKey] = useState("");
  const choice = settings.providers.find(({ id }) => id === provider);
  const reuse = Boolean(choice) && provider === settings.provider && settings.has_api_key;
  const newKey = key.trim() || undefined;
  const canTest = settings.credentials_available && Boolean(choice) && (reuse || Boolean(newKey));
  const canSave = provider === null ? settings.provider !== null : canTest && Boolean(newKey);

  function choose(next: string | null) {
    setProvider(next);
    setKey("");
    editor.clear();
  }

  function changeKey(value: string) {
    setKey(value);
    editor.clear();
  }

  async function save(next: string | null) {
    const saved = await editor.save(
      {
        provider: next,
        api_key: next ? newKey : undefined,
        custom_communities: customCommunities(settings),
      },
      next ? "Discover settings saved." : "Key removed. Discover search is disabled.",
    );
    if (!saved) return;
    setProvider(next);
    setKey("");
  }

  function test() {
    if (choice) void editor.test(choice.id, newKey);
  }

  return { provider, choice, key, reuse, canTest, canSave, choose, changeKey, save, test };
}
