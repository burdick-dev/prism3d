import { type FormEvent, useState } from "react";
import type { Community, DiscoverSettings } from "../../projects/data/api";
import { Banner, Button, Field } from "../../ui";
import { customCommunities, type useEditor } from "./use-editor";

export function Communities({
  settings,
  editor,
}: {
  settings: DiscoverSettings;
  editor: ReturnType<typeof useEditor>;
}) {
  const personal = customCommunities(settings);
  const builtIn = settings.communities.filter(({ custom }) => !custom);

  async function add(community: Community) {
    return editor.save(
      { provider: settings.provider, custom_communities: [...personal, community] },
      "Community added.",
    );
  }

  function remove(domain: string) {
    return editor.save(
      { provider: settings.provider, custom_communities: personal.filter((site) => site.domain !== domain) },
      "Community removed.",
    );
  }

  return (
    <section className="card discover-community-panel">
      <header>
        <h3>Discover communities</h3>
        <p>Add a public model site to your Discover filters. Your choices don’t change anyone else’s.</p>
      </header>
      {builtIn.length ? (
        <div className="discover-built-in">
          <strong>Built-in communities</strong>
          <p>{builtIn.map(({ name }) => name).join(" · ")}</p>
        </div>
      ) : null}
      {personal.length ? (
        <ul className="discover-communities">
          {personal.map(({ domain, name }) => (
            <li key={domain}>
              <div>
                <strong>{name}</strong>
                <p>{domain} · Only you</p>
              </div>
              <Button
                type="button"
                variant="secondary"
                aria-label={`Remove ${name}`}
                disabled={editor.busy}
                onClick={() => void remove(domain)}
              >
                Remove
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      <AddCommunity communities={settings.communities} add={add} busy={editor.busy} />
    </section>
  );
}

function AddCommunity({
  communities,
  add,
  busy,
}: {
  communities: Community[];
  add: (community: Community) => Promise<boolean>;
  busy: boolean;
}) {
  const [name, setName] = useState("");
  const [host, setHost] = useState("");
  const [error, setError] = useState("");

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const domain = host.trim().toLowerCase();
    if (!hostName.test(domain)) {
      setError("Enter a public domain such as models.example, without a path or https://.");
      return;
    }
    if (communities.some((community) => community.domain === domain)) {
      setError("That domain is already a Discover community.");
      return;
    }
    setError("");
    if (name.trim() && (await add({ name: name.trim(), domain }))) {
      setName("");
      setHost("");
    }
  }

  return (
    <form className="discover-settings-form" onSubmit={(event) => void submit(event)}>
      <h4>Add a community</h4>
      <div className="discover-community-fields">
        <Field label="Name" value={name} required disabled={busy} onChange={(event) => setName(event.target.value)} />
        <Field
          label="Domain"
          value={host}
          placeholder="models.example"
          required
          disabled={busy}
          onChange={(event) => {
            setHost(event.target.value);
            setError("");
          }}
        />
      </div>
      <p>This filters search results. It does not connect to the site or sign you in.</p>
      {error ? <Banner>{error}</Banner> : null}
      <div className="discover-settings-actions">
        <Button type="submit" disabled={busy || !name.trim() || !host.trim()}>
          Add community
        </Button>
      </div>
    </form>
  );
}

// A community is a hostname, not a provider URL. The server checks whether it can be saved.
const hostName = /^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*[a-z0-9]$/;
