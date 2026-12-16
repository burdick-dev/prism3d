import { Banner, Button } from "../ui";
import { activeProvider } from "./data/provider";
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
  if (activeProvider(settings.data)) return <Search communities={settings.data.communities} />;
  return <Setup replaceKey={settings.data.key_needs_replacement} />;
}

function Setup({ replaceKey }: { replaceKey: boolean }) {
  return (
    <section className="card project-panel project-setup" aria-labelledby="discover-setup">
      <h2 id="discover-setup">Set up Discover</h2>
      {replaceKey ? <p>Replace your saved API key to use Discover search again.</p> : null}
      <p>Web search is configured in Prism3D Settings → Projects → Discover.</p>
    </section>
  );
}
