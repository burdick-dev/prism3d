import { type ReactNode, useId, useRef, useState } from "react";
import { CheckedTime } from "../../checked-time";
import type { DiscoverSettings, SearchProviderInfo } from "../../projects/data/api";
import { Button } from "../../ui";
import { ScopeBadge } from "../heading";
import { DefaultSearchProvider } from "./default-provider";
import { providerRowId } from "./default-provider-options";
import { ProviderDialog } from "./provider-dialog";
import { BuiltInSearch, discoverGuide } from "./searxng";
import type { useEditor } from "./use-editor";
import { useProviderCheck } from "./use-provider-check";
import "./providers.css";

type Editor = ReturnType<typeof useEditor>;

export function SearchProviders({ settings, editor }: { settings: DiscoverSettings; editor: Editor }) {
  const { providers, credentials_available: vault } = settings;
  const installed = providers.some(({ id }) => id === "searxng");
  const hosted = providers.filter(({ id }) => id !== "searxng");
  return (
    <BuiltInSearch
      installed={installed}
      list={(builtIn, available, catalog) => (
        <ProviderList installed={available}>
          <DefaultSearchProvider settings={settings} catalog={catalog} editor={editor}>
            {builtIn}
            {!available && !hosted.length && <p>No web search providers are available.</p>}
            <HostedSetup available={vault} count={hosted.length} />
            {hosted.map((provider) => (
              <HostedProvider key={provider.id} provider={provider} vault={vault} editor={editor} />
            ))}
          </DefaultSearchProvider>
        </ProviderList>
      )}
    />
  );
}

function ProviderList({ installed, children }: { installed: boolean; children: ReactNode }) {
  const title = useId();
  return (
    <section className="settings-card connection-list" aria-labelledby={title}>
      <div className="settings-heading-row">
        <h3 id={title}>Search providers</h3>
        <ScopeBadge scope="Your profile" />
      </div>
      <p className="quiet">
        {installed
          ? "Discover searches with one provider at a time. Only you can use your hosted connections."
          : "Without built-in search, Discover needs at least one hosted provider."}
      </p>
      {children}
    </section>
  );
}

function HostedSetup({ available, count }: { available: boolean; count: number }) {
  if (available || !count) return null;
  return (
    <p className="quiet">
      To use hosted search, ask the workshop operator to set <code>PROJECT_DISCOVER_KEY</code>.{" "}
      <a href={discoverGuide} target="_blank" rel="noreferrer">
        Set up Discover →
      </a>
    </p>
  );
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
      <fieldset className="connection-row" aria-label={name} id={providerRowId(provider.id)}>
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
  return (
    <>
      {failed ? <span className="check-failed">Not connected</span> : <span className="check-passed">Connected</span>}
      <CheckedTime seconds={checkedAt} />
    </>
  );
}
