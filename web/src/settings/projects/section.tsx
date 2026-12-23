import { type MouseEventHandler, useId } from "react";
import { useAccess } from "../../access";
import { ProjectsUnavailable } from "../../projects/data/api";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { useSectionAvailability } from "../availability";
import { SettingsColumns } from "../columns";
import { AccountsShortcut } from "../connected-accounts/section";
import { SettingsHeading } from "../heading";
import { Communities } from "./communities";
import { SearchProviders } from "./providers";
import { RevisionPolicies } from "./revision-policies";
import { StoragePanel } from "./storage/panel";
import { useStorageSettings } from "./storage/requests";
import { useEditor } from "./use-editor";
import "./settings.css";

export function ProjectsSettings({ onOpenAccounts }: { onOpenAccounts?: MouseEventHandler<HTMLAnchorElement> }) {
  const settings = useDiscoverSettings({ optional: true });
  const admin = useAccess().role === "admin";
  const storage = useStorageSettings(admin);
  const editor = useEditor(settings.refetch);
  const title = useId();
  const discoverUnavailable = isDiscoverUnavailable(settings);
  const unavailable = discoverUnavailable && (!admin || storage.isLoadingError);
  useSectionAvailability("projects", unavailable);
  return (
    <section className="settings-projects" aria-labelledby={title}>
      <h2 id={title} className="settings-sr-only">
        Library
      </h2>
      {settings.isSuccess && editor.action !== "set_default_provider" && (
        <EditorStatus busy={editor.busy} feedback={editor.feedback} />
      )}
      <SettingsColumns layoutKey={discoverUnavailable ? "unavailable" : settings.status}>
        {admin && <StoragePanel storage={storage} />}
        <DiscoverSettingsContent settings={settings} editor={editor} />
        <AccountsShortcut onOpen={onOpenAccounts} />
        {admin ? (
          <ProjectPolicySettings storage={storage} />
        ) : (
          <div className="settings-card">
            <SettingsHeading title="Project configuration">
              Changes apply to the selected project, not just your profile.
            </SettingsHeading>
            <RevisionPolicies locations={[]} />
          </div>
        )}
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
        <Banner code={feedback.code}>{feedback.message}</Banner>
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
  if (feedback?.kind === "error") return <Banner code={feedback.code}>{feedback.message}</Banner>;
  if (feedback?.kind === "success") return <p role="status">{feedback.message}</p>;
  return null;
}
