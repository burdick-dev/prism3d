import { useId } from "react";
import { ProjectsUnavailable } from "../../projects/data/api";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { RevisionPolicies } from "../../projects/revision-policies";
import { Banner, Button } from "../../ui";
import { useSectionAvailability } from "../availability";
import { SettingsHeading } from "../heading";
import { Communities } from "./communities";
import { SearchProvider } from "./provider";
import { StoragePanel } from "./storage/panel";
import { useStorageSettings } from "./storage/requests";
import { useEditor } from "./use-editor";
import "./settings.css";

export function ProjectsSettings() {
  const settings = useDiscoverSettings({ optional: true });
  const storage = useStorageSettings();
  const editor = useEditor(settings.refetch);
  const title = useId();
  const discoverUnavailable = isDiscoverUnavailable(settings);
  const unavailable = discoverUnavailable && storage.isError && !storage.data;
  useSectionAvailability("projects", unavailable);
  if (unavailable) return null;
  return (
    <section className="discover-settings" aria-labelledby={title}>
      <h2 id={title} className="settings-sr-only">
        Projects
      </h2>
      <div className="settings-columns settings-projects">
        <StoragePanel storage={storage} />
        <DiscoverSettingsPanel settings={settings} editor={editor} unavailable={discoverUnavailable} />
        <ProjectPolicySettings storage={storage} />
      </div>
    </section>
  );
}

function ProjectPolicySettings({ storage }: { storage: ReturnType<typeof useStorageSettings> }) {
  return (
    <div className="settings-card settings-project-policies">
      <SettingsHeading title="Project configuration" scope="Workshop" />
      {/* A late first storage response must not remount an editor the user already opened. */}
      {storage.isFetched ? (
        <RevisionPolicies key={storage.data?.revision} locations={storage.data?.locations ?? []} />
      ) : (
        <p role="status">Loading policy scopes…</p>
      )}
    </div>
  );
}

function isDiscoverUnavailable({ data, error }: ReturnType<typeof useDiscoverSettings>) {
  return !data && error instanceof ProjectsUnavailable;
}

function DiscoverSettingsPanel({
  settings,
  editor,
  unavailable,
}: {
  settings: ReturnType<typeof useDiscoverSettings>;
  editor: ReturnType<typeof useEditor>;
  unavailable: boolean;
}) {
  if (unavailable) return null;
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
