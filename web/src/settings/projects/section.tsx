import { useId } from "react";
import { ProjectsUnavailable } from "../../projects/data/api";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { useSectionAvailability } from "../availability";
import { SettingsColumns } from "../columns";
import { SettingsHeading } from "../heading";
import { Communities } from "./communities";
import { CommunityAccounts } from "./community-accounts";
import { SearchProviders } from "./providers";
import { RevisionPolicies } from "./revision-policies";
import { StoragePanel } from "./storage/panel";
import { useStorageSettings } from "./storage/requests";
import { useCommunityAccount } from "./use-community-account";
import { useEditor } from "./use-editor";
import "./settings.css";

export function ProjectsSettings() {
  const settings = useDiscoverSettings({ optional: true });
  const storage = useStorageSettings();
  const account = useCommunityAccount();
  const editor = useEditor(settings.refetch);
  const title = useId();
  const discoverUnavailable = isDiscoverUnavailable(settings);
  const unavailable = discoverUnavailable && storage.isLoadingError && account.unavailable;
  const ready = [settings, storage, account.query].every((query) => query.isFetched);
  useSectionAvailability("projects", unavailable);
  if (unavailable) return null;
  return (
    <section className="settings-projects" aria-labelledby={title}>
      <h2 id={title} className="settings-sr-only">
        Library
      </h2>
      {settings.isSuccess && <EditorStatus busy={editor.busy} feedback={editor.feedback} />}
      <SettingsColumns layoutKey={discoverUnavailable ? "unavailable" : settings.status}>
        <StoragePanel storage={storage} />
        <DiscoverSettingsContent settings={settings} editor={editor} />
        <CommunityAccounts state={account} ready={ready} />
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

function DiscoverSettingsContent({ settings, editor }: DiscoverPanelProps) {
  if (isDiscoverUnavailable(settings)) return null;
  if (settings.isPending) return <p className="settings-card">Loading Discover settings…</p>;
  if (settings.isError) {
    return <SettingsUnavailable editor={editor} retrying={settings.isFetching} />;
  }
  return (
    <>
      <SearchProviders settings={settings.data} editor={editor} />
      <Communities settings={settings.data} editor={editor} />
    </>
  );
}

function SettingsUnavailable({ editor, retrying }: { editor: ReturnType<typeof useEditor>; retrying: boolean }) {
  const { feedback, busy, reload } = editor;
  return (
    <div className="settings-card connection-list">
      {feedback?.kind === "reload-error" ? (
        <Banner>{feedback.message}</Banner>
      ) : (
        <p>Discover settings are unavailable.</p>
      )}
      <Button type="button" variant="secondary" disabled={busy || retrying} onClick={reload}>
        Retry Discover settings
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
