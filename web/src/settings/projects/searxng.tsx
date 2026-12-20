import { type ReactNode, useContext, useEffect, useId, useRef, useState } from "react";
import { DialogVisibility } from "../../dialog-visibility";
import type { SearxngEngines } from "../../projects/data/api";
import { useSearxngEngines } from "../../projects/data/use-discover";
import { Button } from "../../ui";
import { providerRowId } from "./default-provider-options";
import { EnginePicker } from "./searxng-picker";
import { EngineOverview } from "./searxng-summary";
import { useBuiltInCheck } from "./use-provider-check";
import "./searxng.css";

export const discoverGuide = "https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md";
type ProviderList = (row: ReactNode, installed: boolean, catalog: SearxngEngines | null | undefined) => ReactNode;
type Mode = "list" | "overview" | "picker";

function NotInstalled() {
  return (
    <fieldset className="connection-row" aria-label="SearXNG" id={providerRowId("searxng")}>
      <div>
        <strong>SearXNG</strong>
        <p>Not installed on this server</p>
      </div>
      <a href={discoverGuide} target="_blank" rel="noreferrer">
        Setup guide ↗
      </a>
    </fieldset>
  );
}

function useBuiltInNavigation(visible: boolean) {
  const deepLink = window.location.hash === "#searxng-engines";
  const [mode, setMode] = useState<Mode>(deepLink ? "picker" : "list");
  const heading = useRef<HTMLHeadingElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const focusPending = useRef(deepLink);
  function go(next: Mode) {
    focusPending.current = true;
    setMode(next);
  }
  useEffect(() => {
    if (!visible || !focusPending.current) return;
    (mode === "list" ? opener.current : heading.current)?.focus();
    focusPending.current = false;
  }, [mode, visible]);
  return { mode, heading, opener, go };
}

export function BuiltInSearch({ installed, list }: { installed: boolean; list: ProviderList }) {
  const visible = useContext(DialogVisibility);
  const { catalog, save } = useSearxngEngines(installed && visible);
  const { mode, heading, opener, go } = useBuiltInNavigation(visible);
  const selected = catalog.data?.selected;
  const check = useBuiltInCheck(selected);
  const title = useId();
  if (!installed || catalog.data === null) return list(<NotInstalled />, false, null);
  if (mode === "list") {
    return list(
      <fieldset className="connection-row" aria-label="SearXNG" id={providerRowId("searxng")}>
        <div>
          <strong>SearXNG</strong>
          <p>Built in · No key · {engineListLabel(selected, catalog.isFetching)}</p>
        </div>
        <Button ref={opener} type="button" variant="secondary" onClick={() => go("overview")}>
          Manage
        </Button>
      </fieldset>,
      true,
      catalog.isError ? null : catalog.data,
    );
  }
  return (
    <section className="settings-card connection-list searxng-settings" aria-labelledby={title}>
      <h3 id={title} ref={heading} tabIndex={-1}>
        {mode === "overview" ? "Built-in search (SearXNG)" : "Choose search engines"}
      </h3>
      {mode === "overview" ? (
        <EngineOverview
          catalog={catalog}
          check={check}
          saved={save.isSuccess}
          choose={() => {
            save.reset();
            go("picker");
          }}
          back={() => go("list")}
        />
      ) : (
        <EnginePicker
          catalog={catalog}
          save={save}
          cancel={() => go("overview")}
          saved={() => {
            check.clear();
            go("overview");
          }}
        />
      )}
    </section>
  );
}

function engineListLabel(selected: string[] | undefined, fetching: boolean) {
  if (!selected) return fetching ? "Loading engines…" : "Engine selection unavailable";
  return selected.length ? `Engines: ${selected.join(", ")}` : "No search engines chosen yet";
}
