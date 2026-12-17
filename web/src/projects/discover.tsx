import { Banner, Button, PageHeader } from "../ui";
import { activeProvider } from "./data/provider";
import { useDiscoverSearch, useDiscoverSettings } from "./data/use-discover";
import { useLibrary } from "./data/use-library";
import { ImportLink } from "./library/parts";
import { Search } from "./search";
import { ProjectsSections } from "./sections";

export function Discover() {
  const { data } = useLibrary();
  const canImport = data?.storage_configured === true;
  const search = useDiscoverSearch();
  const results = search.data?.kind === "results" ? search.data.results : [];
  return (
    <>
      <PageHeader title="Projects" action={canImport && <ImportLink context={{ results }} />} />
      <ProjectsSections library={false} />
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
  if (activeProvider(settings.data)) {
    return <Search communities={settings.data.communities} canImport={canImport} search={search} />;
  }
  return <Setup replaceKey={settings.data.key_needs_replacement} />;
}

function Setup({ replaceKey }: { replaceKey: boolean }) {
  return (
    <section className="card project-panel project-setup" aria-labelledby="discover-setup">
      <h2 id="discover-setup">Set up Discover</h2>
      {replaceKey ? <p>Replace your saved API key to use Discover search again.</p> : null}
      <p>Web search is configured in Prism3D Settings → Projects.</p>
    </section>
  );
}
