import { useId } from "react";
import { ProjectsUnavailable } from "../../projects/data/api";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { useSectionAvailability } from "../availability";
import { SettingsColumns } from "../columns";
import { SettingsHeading } from "../heading";
import { Communities } from "./communities";
import { SearchProvider } from "./provider";
import { RevisionPolicies } from "./revision-policies";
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
    <section className="settings-projects" aria-labelledby={title}>
      <h2 id={title} className="settings-sr-only">
        Library
      </h2>
      <SettingsColumns layoutKey={String(discoverUnavailable)}>
        <StoragePanel storage={storage} />
        <DiscoverSettingsPanel settings={settings} editor={editor} unavailable={discoverUnavailable} />
        <ProjectPolicySettings storage={storage} />
      </SettingsColumns>
    </section>
  );
}

function ProjectPolicySettings({ storage }: { storage: ReturnType<typeof useStorageSettings> }) {
  return (
    <div className="settings-card">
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

type DiscoverPanelProps = {
  settings: ReturnType<typeof useDiscoverSettings>;
  editor: ReturnType<typeof useEditor>;
};

function DiscoverSettingsPanel({ unavailable, ...props }: DiscoverPanelProps & { unavailable: boolean }) {
  if (unavailable) return null;
  return (
    <div className="discover-settings-panels">
      <DiscoverSettingsContent {...props} />
    </div>
  );
}

function DiscoverSettingsContent({ settings, editor }: DiscoverPanelProps) {
  if (settings.isPending) return <p>Loading Discover settings…</p>;
  if (!settings.data || (settings.isError && editor.feedback?.kind === "reload-error")) {
    return <SettingsUnavailable editor={editor} retrying={settings.isFetching} />;
  }
  return (
    <>
      <EditorStatus operation={editor.operation} feedback={editor.feedback} />
      <SearchProvider settings={settings.data} editor={editor} />
      <Communities settings={settings.data} editor={editor} />
    </>
  );
}

function SettingsUnavailable({ editor, retrying }: { editor: ReturnType<typeof useEditor>; retrying: boolean }) {
  const { feedback, busy, reload } = editor;
  return (
    <>
      {feedback?.kind === "reload-error" ? (
        <Banner>{feedback.message}</Banner>
      ) : (
        <p>Discover settings are unavailable.</p>
      )}
      <Button type="button" variant="secondary" disabled={busy || retrying} onClick={reload}>
        Retry Discover settings
      </Button>
    </>
  );
}

function EditorStatus({ operation, feedback }: Pick<ReturnType<typeof useEditor>, "operation" | "feedback">) {
  if (isCommunityChange(operation)) return <p role="status">Updating Discover settings…</p>;
  if (!feedback) return null;
  if (feedback.kind === "error" && isCommunityChange(feedback.action)) return <Banner>{feedback.message}</Banner>;
  if (feedback.kind === "success" && feedback.action !== "test_provider") {
    return <p role="status">{feedback.message}</p>;
  }
  return null;
}

function isCommunityChange(action: ReturnType<typeof useEditor>["operation"]) {
  return action === "add_community" || action === "remove_community";
}
