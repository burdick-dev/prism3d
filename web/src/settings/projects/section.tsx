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
  if (settings.isPending || refreshingOnOpen(settings, editor.busy)) {
    return <p role="status">Loading Discover settings…</p>;
  }
  if (settings.isError) {
    return <SettingsUnavailable editor={editor} />;
  }
  return (
    <div className="discover-settings-panels">
      <EditorStatus busy={editor.busy} feedback={editor.feedback} />
      <SearchProvider settings={settings.data} editor={editor} />
      <Communities settings={settings.data} editor={editor} />
    </div>
  );
}

function refreshingOnOpen(settings: ReturnType<typeof useDiscoverSettings>, editing: boolean) {
  return settings.isFetching && !editing;
}

function SettingsUnavailable({ editor }: { editor: ReturnType<typeof useEditor> }) {
  const { feedback, busy, reload } = editor;
  return (
    <div className="discover-settings-panels">
      <Banner>{feedback?.kind === "reload-error" ? feedback.message : "Projects settings are unavailable."}</Banner>
      <Button type="button" variant="secondary" disabled={busy} onClick={reload}>
        Try again
      </Button>
    </div>
  );
}

function EditorStatus({ busy, feedback }: Pick<ReturnType<typeof useEditor>, "busy" | "feedback">) {
  if (busy) return <p role="status">Updating Discover settings…</p>;
  if (feedback?.kind === "error") return <Banner>{feedback.message}</Banner>;
  if (feedback?.kind === "success") return <p role="status">{feedback.message}</p>;
  return null;
}
