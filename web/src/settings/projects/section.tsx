import { useId, useState } from "react";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { Communities } from "./communities";
import { SearchProvider } from "./provider";
import { useEditor } from "./use-editor";
import "./settings.css";

export function ProjectsSettings() {
  const [open, setOpen] = useState(false);
  const settings = useDiscoverSettings(open);
  const editor = useEditor(settings.refetch);
  const title = useId();
  const panel = useId();
  return (
    <section className="discover-settings" aria-labelledby={title}>
      <header className="section-head">
        <h2 id={title}>Projects</h2>
        <p>Manage Discover search for your profile.</p>
      </header>
      <Button
        aria-expanded={open}
        aria-controls={panel}
        type="button"
        variant="secondary"
        disabled={editor.busy}
        onClick={() => {
          editor.clear();
          setOpen(!open);
        }}
      >
        Discover
      </Button>
      <div id={panel} hidden={!open}>
        {open ? <DiscoverSettingsPanel settings={settings} editor={editor} /> : null}
      </div>
    </section>
  );
}

function DiscoverSettingsPanel({
  settings,
  editor,
}: {
  settings: ReturnType<typeof useDiscoverSettings>;
  editor: ReturnType<typeof useEditor>;
}) {
  if (settings.isPending || (settings.isFetching && !editor.busy)) {
    return <p role="status">Loading Discover settings…</p>;
  }
  if (settings.isError) {
    return (
      <div className="discover-settings-panels">
        <Banner>{editor.feedback?.error ?? "Projects settings are unavailable."}</Banner>
        <Button
          type="button"
          variant="secondary"
          disabled={settings.isFetching}
          onClick={() => void settings.refetch()}
        >
          Try again
        </Button>
      </div>
    );
  }
  return (
    <div className="discover-settings-panels">
      {editor.feedback?.error ? <Banner>{editor.feedback.error}</Banner> : null}
      {editor.feedback?.success ? <p role="status">{editor.feedback.success}</p> : null}
      {editor.busy ? <p role="status">Updating Discover settings…</p> : null}
      <SearchProvider settings={settings.data} editor={editor} />
      <Communities settings={settings.data} editor={editor} />
    </div>
  );
}
