import { useId, useRef, useState } from "react";
import type { DiscoverSettings, SearchProviderInfo } from "../../projects/data/api";
import { Button } from "../../ui";
import { ScopeBadge } from "../heading";
import { ProviderDialog } from "./provider-dialog";
import type { useEditor } from "./use-editor";
import { useProviderCheck } from "./use-provider-check";
import "./providers.css";

const guide = "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md";
type Editor = ReturnType<typeof useEditor>;

export function SearchProviders({ settings, editor }: { settings: DiscoverSettings; editor: Editor }) {
  const title = useId();
  const { providers, credentials_available: vault } = settings;
  const installed = providers.some(({ id }) => id === "searxng");
  const hosted = providers.filter(({ id }) => id !== "searxng");
  return (
    <section className="settings-card search-providers" aria-labelledby={title}>
      <div className="settings-heading-row">
        <h3 id={title}>Search providers</h3>
        <ScopeBadge scope="Your profile" />
      </div>
      <p className="quiet">
        {installed
          ? "Discover searches with one provider at a time. Only you can use your hosted connections."
          : "Without built-in search, Discover needs at least one hosted provider."}
      </p>
      <BuiltInSearch installed={installed} />
      {!providers.length && <p>No web search providers are available.</p>}
      {!vault && hosted.length > 0 && (
        <p className="quiet">
          To use hosted search, ask the workshop operator to set <code>PROJECT_DISCOVER_KEY</code>.{" "}
          <a href={guide} target="_blank" rel="noreferrer">
            Set up Discover →
          </a>
        </p>
      )}
      {hosted.map((provider) => (
        <HostedProvider key={provider.id} provider={provider} vault={vault} editor={editor} />
      ))}
    </section>
  );
}

function BuiltInSearch({ installed }: { installed: boolean }) {
  const { busy, result, test } = useProviderCheck("searxng");
  const failed = result && !result.passed;
  return (
    <fieldset className="search-provider" aria-label="SearXNG">
      <div>
        <strong>SearXNG</strong>
        {installed ? (
          <>
            <p>Built-in default · No key · Sends your query to upstream search engines.</p>
            <p role="status">{busy ? "Checking…" : failed ? "Installed · Not responding" : result && "Connected"}</p>
          </>
        ) : (
          <p>Not installed on this server</p>
        )}
      </div>
      {installed ? (
        <Button type="button" variant="secondary" disabled={busy} onClick={test}>
          {failed ? "Retry" : "Test connection"}
        </Button>
      ) : (
        <a href={guide} target="_blank" rel="noreferrer">
          Setup guide ↗
        </a>
      )}
    </fieldset>
  );
}

function HostedProvider({ provider, vault, editor }: { provider: SearchProviderInfo; vault: boolean; editor: Editor }) {
  const { name, has_api_key, key_needs_replacement } = provider;
  const saved = has_api_key || key_needs_replacement;
  const [open, setOpen] = useState(false);
  const heading = useRef<HTMLElement>(null);
  const check = useProviderCheck(provider.id);
  return (
    <>
      <fieldset className="search-provider" aria-label={name}>
        <div>
          <strong ref={heading} tabIndex={-1}>
            {name}
          </strong>
          <p>{saved ? <ConnectionStatus provider={provider} vault={vault} check={check} /> : "Not added"}</p>
        </div>
        <Button
          type="button"
          variant="secondary"
          disabled={editor.busy || (!saved && !vault)}
          onClick={() => {
            editor.clear();
            setOpen(true);
          }}
        >
          {saved ? "Manage" : "Add"}
        </Button>
      </fieldset>
      {open && (
        <ProviderDialog
          provider={provider}
          vault={vault}
          saved={saved}
          editor={editor}
          check={check}
          close={() => setOpen(false)}
          fallbackFocus={() => heading.current}
        >
          <ConnectionStatus provider={provider} vault={vault} check={check} />
        </ProviderDialog>
      )}
    </>
  );
}

function ConnectionStatus({
  provider,
  vault,
  check,
}: {
  provider: SearchProviderInfo;
  vault: boolean;
  check: ReturnType<typeof useProviderCheck>;
}) {
  if (check.busy) return <>Checking…</>;
  if (!vault) return <>Hosted search unavailable</>;
  if (provider.key_needs_replacement) return <>Not connected · Replace key</>;
  const { checked_at } = provider;
  const timestamp = check.result?.at ?? (checked_at === null ? null : checked_at * 1000);
  if (timestamp === null) return <>Saved · Not checked yet</>;
  const checked = new Date(timestamp);
  const failed = check.result?.passed === false;
  return (
    <>
      <span className={failed ? "check-failed" : "check-passed"}>{failed ? "Not connected" : "Connected"}</span>
      <time dateTime={checked.toISOString()}>
        Checked {checked.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}
      </time>
    </>
  );
}
