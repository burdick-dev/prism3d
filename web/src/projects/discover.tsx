import { Banner, Button, PageHeader } from "../ui";
import { availableProviders } from "./data/provider";
import { useDiscoverSearch, useDiscoverSettings } from "./data/use-discover";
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
  const providers = availableProviders(settings.data);
  if (providers.length) {
    return (
      <Search providers={providers} communities={settings.data.communities} canImport={canImport} search={search} />
    );
  }
  return <Setup replaceKey={settings.data.providers.some((provider) => provider.key_needs_replacement)} />;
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
