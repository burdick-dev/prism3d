import { type FormEvent, useState } from "react";
import type { Community, DiscoverSettings } from "../../projects/data/api";
import { Banner, Button, Field } from "../../ui";
import { ScopeBadge } from "../heading";
import type { useEditor } from "./use-editor";

export function Communities({
  settings,
  editor,
}: {
  settings: DiscoverSettings;
  editor: ReturnType<typeof useEditor>;
}) {
  const personal = settings.communities.filter(({ custom }) => custom);
  const builtIn = settings.communities.filter(({ custom }) => !custom);

  return (
    <section className="card discover-community-panel">
      <header>
        <div className="settings-heading-row">
          <h3>Discover communities</h3>
          <ScopeBadge scope="Your profile" />
        </div>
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
                onClick={() => void editor.save({ action: "remove_community", domain })}
              >
                Remove
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      <AddCommunity communities={settings.communities} editor={editor} />
    </section>
  );
}

function AddCommunity({ communities, editor }: { communities: Community[]; editor: ReturnType<typeof useEditor> }) {
  const [name, setName] = useState("");
  const [host, setHost] = useState("");
  const [error, setError] = useState("");

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const domain = host.trim().toLowerCase();
    const problem = domainProblem(domain, communities);
    setError(problem);
    if (problem) return;
    const community = { name: name.trim(), domain };
    if (community.name && (await editor.save({ action: "add_community", community }))) {
      setName("");
      setHost("");
    }
  }

  return (
    <form className="discover-settings-form" onSubmit={(event) => void submit(event)}>
      <h4>Add a community</h4>
      <div className="discover-community-fields">
        <Field
          label="Name"
          value={name}
          required
          disabled={editor.busy}
          onChange={(event) => setName(event.target.value)}
        />
        <Field
          label="Domain"
          value={host}
          placeholder="models.example"
          required
          disabled={editor.busy}
          onChange={(event) => {
            setHost(event.target.value);
            setError("");
          }}
        />
      </div>
      <p>This filters search results. It does not connect to the site or sign you in.</p>
      {error ? <Banner>{error}</Banner> : null}
      <div className="discover-settings-actions">
        <Button type="submit" disabled={editor.busy || !name.trim() || !host.trim()}>
          Add community
        </Button>
      </div>
    </form>
  );
}

// A community is a hostname, not a provider URL. The server checks whether it can be saved.
const hostName = /^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*[a-z0-9]$/;

function domainProblem(domain: string, communities: Community[]) {
  if (!hostName.test(domain)) return "Enter a public domain such as models.example, without a path or https://.";
  if (communities.some((community) => community.domain === domain)) {
    return "That domain is already a Discover community.";
  }
  return "";
}
