import { useId } from "react";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { Communities } from "./communities";
import { SearchProvider } from "./provider";
import { useEditor } from "./use-editor";
import "./settings.css";

export function ProjectsSettings() {
  const settings = useDiscoverSettings();
  const editor = useEditor(settings.refetch);
  const title = useId();
  return (
    <section className="discover-settings" aria-labelledby={title}>
      <header className="section-head">
        <h2 id={title}>Projects</h2>
        <p>Manage Discover search for your profile.</p>
      </header>
      <DiscoverSettingsPanel settings={settings} editor={editor} />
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
  if (settings.isPending || refreshingOutsideEdit(settings, editor.busy)) {
    return <p>Loading Discover settings…</p>;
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

function refreshingOutsideEdit(settings: ReturnType<typeof useDiscoverSettings>, editing: boolean) {
  return settings.isFetching && !editing;
}

function SettingsUnavailable({ editor }: { editor: ReturnType<typeof useEditor> }) {
  const { feedback, busy, reload } = editor;
  return (
    <div className="discover-settings-panels">
      {feedback?.kind === "reload-error" ? (
        <Banner>{feedback.message}</Banner>
      ) : (
        <p>Projects settings are unavailable.</p>
      )}
      <Button type="button" variant="secondary" disabled={busy} onClick={reload}>
        Retry Projects settings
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
