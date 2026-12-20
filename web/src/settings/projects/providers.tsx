import { useId, useRef, useState } from "react";
import type { DiscoverSettings, SearchProviderInfo } from "../../projects/data/api";
import { Banner, Button } from "../../ui";
import { ScopeBadge } from "../heading";
import { ProviderDialog } from "./provider-dialog";
import { requestLimit, type useEditor } from "./use-editor";
import { useBuiltInCheck, useProviderCheck } from "./use-provider-check";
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
      <HostedSetup available={vault} count={hosted.length} />
      {hosted.map((provider) => (
        <HostedProvider key={provider.id} provider={provider} vault={vault} editor={editor} />
      ))}
    </section>
  );
}

function HostedSetup({ available, count }: { available: boolean; count: number }) {
  if (available || !count) return null;
  return (
    <p className="quiet">
      To use hosted search, ask the workshop operator to set <code>PROJECT_DISCOVER_KEY</code>.{" "}
      <a href={guide} target="_blank" rel="noreferrer">
        Set up Discover →
      </a>
    </p>
  );
}

function BuiltInSearch({ installed }: { installed: boolean }) {
  return (
    <fieldset className="search-provider" aria-label="SearXNG">
      {installed ? (
        <InstalledSearch />
      ) : (
        <>
          <div>
            <strong>SearXNG</strong>
            <p>Not installed on this server</p>
          </div>
          <a href={guide} target="_blank" rel="noreferrer">
            Setup guide ↗
          </a>
        </>
      )}
    </fieldset>
  );
}

function InstalledSearch() {
  const { busy, passed, limited, test } = useBuiltInCheck();
  return (
    <>
      <div>
        <strong>SearXNG</strong>
        <p>Built-in default · No key · Sends your query to upstream search engines.</p>
        <p role="status">{builtInStatus(busy, passed)}</p>
        {limited && !busy && <Banner>{requestLimit}</Banner>}
      </div>
      <Button type="button" variant="secondary" disabled={busy} onClick={test}>
        {passed === false ? "Retry" : "Test connection"}
      </Button>
    </>
  );
}

function builtInStatus(busy: boolean, passed?: boolean) {
  if (busy) return "Checking…";
  if (passed === undefined) return null;
  return passed ? "Connected" : "Installed · Not responding";
}

function HostedProvider({ provider, vault, editor }: { provider: SearchProviderInfo; vault: boolean; editor: Editor }) {
  const { name, has_api_key, key_needs_replacement } = provider;
  const saved = has_api_key || key_needs_replacement;
  const revision = provider.connection_revision;
  const [selected, setSelected] = useState<string | null>(null);
  const heading = useRef<HTMLElement>(null);
  const close = () => setSelected(null);
  const check = useProviderCheck(provider.id, editor, close);
  const status = <ConnectionStatus provider={provider} vault={vault} check={check} />;
  return (
    <>
      <fieldset className="search-provider" aria-label={name}>
        <div>
          <strong ref={heading} tabIndex={-1}>
            {name}
          </strong>
          <p>{saved ? status : "Not added"}</p>
        </div>
        <ProviderButton
          saved={saved}
          vault={vault}
          busy={editor.busy}
          open={() => {
            editor.clear();
            check.clear();
            setSelected(revision);
          }}
        />
      </fieldset>
      {selected === revision && (
        <ProviderDialog
          provider={provider}
          vault={vault}
          saved={saved}
          editor={editor}
          check={check}
          close={close}
          fallbackFocus={() => heading.current}
        >
          {status}
        </ProviderDialog>
      )}
    </>
  );
}

function ProviderButton({
  saved,
  vault,
  busy,
  open,
}: {
  saved: boolean;
  vault: boolean;
  busy: boolean;
  open: () => void;
}) {
  return (
    <Button type="button" variant="secondary" disabled={busy || (!saved && !vault)} onClick={open}>
      {saved ? "Manage" : "Add"}
    </Button>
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
  return <CheckResult checkedAt={provider.checked_at} failed={!!provider.connection_error} />;
}

function CheckResult({ checkedAt, failed }: { checkedAt: number | null; failed: boolean }) {
  if (checkedAt === null) return <>Saved · Not checked yet</>;
  const checked = new Date(checkedAt * 1000);
  return (
    <>
      {failed ? <span className="check-failed">Not connected</span> : <span className="check-passed">Connected</span>}
      <time dateTime={checked.toISOString()}>
        Checked {checked.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}
      </time>
    </>
  );
}
