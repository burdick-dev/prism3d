import { Banner, Button, PageHeader } from "../ui";
import type { DiscoverSettings } from "./data/api";
import { hasBuiltInSearch, initialProvider } from "./data/provider";
import { useDiscoverSearch, useDiscoverSettings, useSearxngCatalog } from "./data/use-discover";
import { useLibrary } from "./data/use-library";
import { ImportLink } from "./library/parts";
import { Search } from "./search";
import { LibrarySections } from "./sections";

export function Discover() {
  const { data } = useLibrary();
  const canImport = data?.storage_configured === true;
  const search = useDiscoverSearch();
  const results = search.matches?.results ?? [];
  return (
    <>
      <PageHeader title="Library" action={canImport && <ImportLink context={{ results }} />} />
      <LibrarySections discover />
      <DiscoverContent canImport={canImport} search={search} />
    </>
  );
}

function DiscoverContent({ canImport, search }: { canImport: boolean; search: ReturnType<typeof useDiscoverSearch> }) {
  const settings = useDiscoverSettings();
  if (settings.isPending) return <p role="status">Loading Discover…</p>;
  if (settings.isError) {
    return (
      <section className="card project-panel">
        <Banner>Discover settings are unavailable.</Banner>
        <Button
          type="button"
          variant="secondary"
          disabled={settings.isFetching}
          onClick={() => void settings.refetch()}
        >
          Try again
        </Button>
      </section>
    );
  }
  return <ConfiguredDiscover settings={settings.data} canImport={canImport} search={search} />;
}

function ConfiguredDiscover({
  settings,
  canImport,
  search,
}: {
  settings: DiscoverSettings;
  canImport: boolean;
  search: ReturnType<typeof useDiscoverSearch>;
}) {
  const catalog = useSearxngCatalog(hasBuiltInSearch(settings));
  // A saved hosted default can search even while Discover checks the built-in options.
  const needsCatalog = !settings.default_provider || settings.default_provider === "searxng";
  if (needsCatalog && catalog.isLoading) return <p role="status">Loading search providers…</p>;
  const initial = initialProvider(settings, catalog.data);
  if (initial)
    return <Search settings={settings} initial={initial} catalog={catalog} canImport={canImport} search={search} />;
  return (
    <Setup replaceKey={settings.providers.some((provider) => provider.key_needs_replacement || provider.key_refused)} />
  );
}

function Setup({ replaceKey }: { replaceKey: boolean }) {
  return (
    <section className="card project-panel project-setup" aria-labelledby="discover-setup">
      <h2 id="discover-setup">Discover needs a search provider</h2>
      <p>
        {replaceKey
          ? "Replace your saved API key to use Discover search again."
          : "Connect a search provider in Settings → Library."}
      </p>
      <a className="project-open" href="/settings?category=projects">
        Open Library settings
      </a>
    </section>
  );
}
