import { type ReactNode, useId } from "react";
import type { DiscoverSettings, SearxngEngines } from "../../projects/data/api";
import { Banner, Button } from "../../ui";
import { defaultProviderOptions, type ProviderOption } from "./default-provider-options";
import { DefaultProviderPicker, DefaultProviderSummary } from "./default-provider-views";
import { useDefaultProvider } from "./use-default-provider";
import type { useEditor } from "./use-editor";
import "./default-provider.css";

export function DefaultSearchProvider({
  settings,
  catalog,
  editor,
  children,
}: {
  settings: DiscoverSettings;
  catalog: SearxngEngines | null | undefined;
  editor: ReturnType<typeof useEditor>;
  children: ReactNode;
}) {
  const model = defaultProviderOptions(settings, catalog);
  const loading = catalog === undefined;
  const panel = useDefaultProvider(model, loading, editor);
  const { view, opener, go, busy } = panel;
  return (
    <>
      <div id="discover-default-provider">
        {view === "list" ? (
          <fieldset className="connection-row" aria-label="Default for Discover">
            <div>
              <strong>Default for Discover</strong>
              <p>{rowDetail(model.current, loading)}</p>
            </div>
            <Button type="button" variant="secondary" ref={opener} disabled={busy} onClick={() => go("entry")}>
              Change
            </Button>
          </fieldset>
        ) : (
          <DefaultProviderPanel {...{ model, panel, settings }} />
        )}
      </div>
      <div className="default-provider-rows" hidden={view !== "list"}>
        {children}
      </div>
    </>
  );
}

type PanelProps = {
  model: ReturnType<typeof defaultProviderOptions>;
  panel: ReturnType<typeof useDefaultProvider>;
  settings: DiscoverSettings;
};

function DefaultProviderPanel(props: PanelProps) {
  const { view, heading, feedback } = props.panel;
  const title = useId();
  return (
    <section className="default-provider-panel" aria-labelledby={title}>
      <h4 id={title} ref={heading} tabIndex={-1}>
        {view === "picker" ? "Choose a default search provider" : "Default search provider"}
      </h4>
      {feedback?.kind === "error" && <Banner code={feedback.code}>{feedback.message}</Banner>}
      <PanelBody {...props} title={title} />
    </section>
  );
}

function PanelBody({ model, panel, settings, title }: PanelProps & { title: string }) {
  const { current, first, options } = model;
  const { view, draft, choose, go, save, busy, saving, feedback } = panel;
  const back = () => go("list");
  switch (view) {
    case "picker":
      return (
        <DefaultProviderPicker
          {...{ draft, choose, options, current, busy, saving, title }}
          save={() => void save(draft)}
          cancel={back}
        />
      );
    case "summary": {
      const manage = canManage(settings, current)
        ? { label: `Manage ${current.name}`, open: () => go("list", current.id) }
        : undefined;
      return (
        <DefaultProviderSummary
          {...{ current, first, busy, saving, manage, back }}
          saved={feedback?.kind === "success"}
          change={() => go("picker")}
          clear={() => void save(null)}
        />
      );
    }
    case "loading":
      return (
        <>
          <p role="status">Loading search engines…</p>
          <Button type="button" variant="secondary" onClick={back}>
            Back to Search providers
          </Button>
        </>
      );
    case "list":
      return null;
  }
  return undefined;
}

function canManage(settings: DiscoverSettings, current?: ProviderOption): current is ProviderOption {
  if (!current || current.usable) return false;
  return current.id === "searxng" || settings.providers.some(({ id }) => id === current.id);
}

function rowDetail(current: ProviderOption | undefined, loadingEngines: boolean) {
  if (!current) return "None · Opens with the first provider you can use";
  if (current.id === "searxng" && loadingEngines) return `${current.name} · Loading search engines…`;
  const detail = current.usable ? "Discover opens with it" : "Unavailable · Discover does not switch for you";
  return (
    <span className={current.usable ? undefined : "default-provider-unavailable"}>{`${current.name} · ${detail}`}</span>
  );
}
