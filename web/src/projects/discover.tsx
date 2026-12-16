import { Banner, Button } from "../ui";
import type { DiscoverSettings } from "./data/api";
import { useDiscoverSettings } from "./data/use-discover";
import { Search } from "./search";

export function Discover() {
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
  return isConfigured(settings.data) ? <Search communities={settings.data.communities} /> : <Setup />;
}

function isConfigured(settings: DiscoverSettings) {
  return (
    settings.credentials_available &&
    settings.has_api_key &&
    settings.providers.some(({ id }) => id === settings.provider)
  );
}

function Setup() {
  return (
    <section className="card project-panel project-setup" aria-labelledby="discover-setup">
      <h2 id="discover-setup">Set up Discover</h2>
      <p>Web search is configured in Prism3D Settings → Projects → Discover.</p>
    </section>
  );
}
