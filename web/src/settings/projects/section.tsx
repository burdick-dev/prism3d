import { useId } from "react";
import { ProjectsUnavailable } from "../../projects/data/api";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { Communities } from "./communities";
import { SearchProvider } from "./provider";
import { StoragePanel } from "./storage/panel";
import { useStorageSettings } from "./storage/requests";
import { useEditor } from "./use-editor";
import "./settings.css";

export function ProjectsSettings() {
  const settings = useDiscoverSettings();
  const storage = useStorageSettings();
  const editor = useEditor(settings.refetch);
  const title = useId();
  // Deployments can omit Projects, but a storage response is enough to show the section without Discover.
  const discoverUnavailable = !settings.data && settings.error instanceof ProjectsUnavailable;
  if (discoverUnavailable && !storage.data) return null;
  return (
    <section className="discover-settings" aria-labelledby={title} hidden={!settings.isFetched && !storage.data}>
      <header className="section-head">
        <h2 id={title}>Projects</h2>
        <p>Manage workshop storage and Discover search for your profile.</p>
      </header>
      {discoverUnavailable ? null : <DiscoverSettingsPanel settings={settings} editor={editor} />}
      <StoragePanel storage={storage} />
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
  if (settings.isPending) return <p>Loading Discover settings…</p>;
  if (settings.isError) {
    return <SettingsUnavailable editor={editor} retrying={settings.isFetching} />;
  }
  return (
    <div className="discover-settings-panels">
      <EditorStatus busy={editor.busy} feedback={editor.feedback} />
      <SearchProvider settings={settings.data} editor={editor} />
      <Communities settings={settings.data} editor={editor} />
    </div>
  );
}

function SettingsUnavailable({ editor, retrying }: { editor: ReturnType<typeof useEditor>; retrying: boolean }) {
  const { feedback, busy, reload } = editor;
  return (
    <div className="discover-settings-panels">
      {feedback?.kind === "reload-error" ? (
        <Banner>{feedback.message}</Banner>
      ) : (
        <p>Projects settings are unavailable.</p>
      )}
      <Button type="button" variant="secondary" disabled={busy || retrying} onClick={reload}>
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
