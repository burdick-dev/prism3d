import { useId } from "react";
import { ProjectsUnavailable } from "../../projects/data/api";
import { useDiscoverSettings } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { useSectionAvailability } from "../availability";
import { SettingsColumns } from "../columns";
import { ScopeBadge, SettingsHeading } from "../heading";
import { Communities } from "./communities";
import { SearchProviders } from "./providers";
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
  if (settings.isError) {
    return <SettingsUnavailable editor={editor} retrying={settings.isFetching} />;
  }
  return (
    <>
      <EditorStatus busy={editor.busy} feedback={editor.feedback} />
      <SearchProviders settings={settings.data} editor={editor} />
      <Communities settings={settings.data} editor={editor} />
      <CommunityAccounts />
    </>
  );
}

// A public search result never authorizes an account connection. Offer sign-in
// only once a community supports a permitted integration for this application.
function CommunityAccounts() {
  const heading = useId();
  return (
    <section className="card discover-community-panel" aria-labelledby={heading}>
      <header>
        <div className="settings-heading-row">
          <h3 id={heading}>Community accounts</h3>
          <ScopeBadge scope="Your profile" />
        </div>
        <p>
          Community connections aren’t available yet. Search, model details and Open on site work without an account.
          You can still import a file you downloaded yourself.
        </p>
      </header>
      <ul className="discover-communities">
        {["Bambu Cloud (MakerWorld)", "Printables (Prusa account)", "Thingiverse", "MyMiniFactory"].map((name) => (
          <li key={name}>
            <strong>{name}</strong>
            <p>Not available yet</p>
          </li>
        ))}
      </ul>
    </section>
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

function EditorStatus({ busy, feedback }: Pick<ReturnType<typeof useEditor>, "busy" | "feedback">) {
  if (busy) return <p role="status">Updating Discover settings…</p>;
  if (feedback?.kind === "error") return <Banner>{feedback.message}</Banner>;
  if (feedback?.kind === "success") return <p role="status">{feedback.message}</p>;
  return null;
}
