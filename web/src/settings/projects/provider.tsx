import { useEffect, useId, useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import type { DiscoverConnectionStatus, DiscoverSettings, SettingsAction } from "../../projects/data/api";
import { Banner } from "../../ui";
import { ScopeBadge } from "../heading";
import { ConnectionSummary, type SavedConnectionStatus } from "../saved-connection";
import type { ProviderSubmission } from "./provider-draft";
import { ProviderForm } from "./provider-form";
import { testFailed, type useEditor } from "./use-editor";
import "./provider.css";

type Editor = ReturnType<typeof useEditor>;
type Props = { settings: DiscoverSettings; editor: Editor };
type Check = { provider: string; previous?: DiscoverConnectionStatus; status: DiscoverConnectionStatus };

const viewCopy = {
  title: "Discover search",
  description: "Choose how Discover searches the web for your profile.",
};
const editCopy = {
  title: "Edit Discover search",
  description: "Change the provider or replace the key. Changing the provider needs a key for the new provider.",
};

export function SearchProvider({ settings, editor }: Props) {
  const [editing, setEditing] = useState(false);
  const [removing, setRemoving] = useState(false);
  const connection = useProviderCheck(settings, editor);
  const heading = useRef<HTMLHeadingElement>(null);
  const [focusRequest, focusHeading] = useState(0);
  const headingId = useId();
  const statusId = settings.has_api_key && !editing ? `${headingId}-status` : undefined;
  const copy = editing ? editCopy : viewCopy;

  useEffect(() => {
    if (focusRequest) heading.current?.focus();
  }, [focusRequest]);

  function returnFocus() {
    focusHeading((request) => request + 1);
  }

  function closeForm() {
    setEditing(false);
    returnFocus();
  }

  async function saveKeyChange(update: Extract<SettingsAction, { action: "save_provider" | "remove_provider" }>) {
    const saved = await editor.save(update);
    if (saved) connection.clearCheck();
    return saved;
  }

  async function submit(draft: ProviderSubmission) {
    const done =
      draft.action === "test_saved" ? await connection.test(draft.provider, "form") : await saveKeyChange(draft);
    if (done) closeForm();
  }

  async function remove() {
    if (!(await saveKeyChange({ action: "remove_provider" }))) return;
    setRemoving(false);
    returnFocus();
  }

  function edit() {
    editor.clear();
    setEditing(true);
  }

  return (
    <section className="settings-card discover-provider" aria-labelledby={headingId}>
      <header>
        <div className="settings-heading-row">
          <h3 id={headingId} ref={heading} tabIndex={-1} aria-describedby={statusId}>
            {copy.title}
          </h3>
          <ScopeBadge scope="Your profile" />
        </div>
        <p>{copy.description}</p>
      </header>
      <CredentialNotice settings={settings} editing={editing} />
      {statusId ? (
        <ProviderSummary
          statusId={statusId}
          settings={settings}
          editor={editor}
          status={connection.status}
          test={connection.testFromSummary}
          edit={edit}
          remove={() => {
            editor.clear();
            setRemoving(true);
          }}
        />
      ) : (
        <ProviderForm
          settings={settings}
          editor={editor}
          editing={editing}
          submit={submit}
          cancel={() => {
            editor.clear();
            closeForm();
          }}
        />
      )}
      {removing ? <RemoveKeyDialog editor={editor} remove={remove} cancel={() => setRemoving(false)} /> : null}
    </section>
  );
}

function useProviderCheck(settings: DiscoverSettings, editor: Editor) {
  const [check, setCheck] = useState<Check>();

  async function test(provider: string, source: "form" | "summary") {
    const result = await editor.test(provider);
    const passed = result === "success";
    if (passed || (source === "summary" && result === "error")) {
      const checked_at = new Date().toISOString();
      const status: DiscoverConnectionStatus = passed
        ? { state: "connected", checked_at }
        : { state: "not_connected", checked_at, reason: testFailed };
      setCheck({ provider, previous: settings.status, status });
    }
    return passed;
  }

  function testFromSummary() {
    if (settings.provider) void test(settings.provider, "summary");
  }

  return { status: providerStatus(settings, check), test, testFromSummary, clearCheck: () => setCheck(undefined) };
}

function providerStatus(settings: DiscoverSettings, check: Check | undefined): SavedConnectionStatus {
  // Use the attempt only when a refresh did not supply a newer status for the saved provider.
  if (check && check.provider === settings.provider && check.previous === settings.status) return check.status;
  if (settings.status) return settings.status;
  return settings.key_needs_replacement
    ? { state: "not_connected", reason: replacementRequired }
    : { state: "unchecked" };
}

function ProviderSummary({
  statusId,
  settings,
  editor,
  status,
  test,
  edit,
  remove,
}: Props & {
  statusId: string;
  status: SavedConnectionStatus;
  test: () => void;
  edit: () => void;
  remove: () => void;
}) {
  const { provider } = settings;
  const name = settings.providers.find(({ id }) => id === provider)?.name ?? provider ?? "Unavailable";

  return (
    <ConnectionSummary
      statusId={statusId}
      status={status}
      testing={editor.operation === "test_provider"}
      busy={editor.busy}
      notice={editor.feedback?.kind === "rate-limited" ? <Banner>{editor.feedback.message}</Banner> : null}
      identity={
        <>
          <span className="saved-connection-label">Provider</span>
          <div>{name}</div>
        </>
      }
      details={
        <>
          <span className="saved-connection-label">API key</span>
          <div>Saved · never shown again</div>
        </>
      }
      onTest={test}
      onEdit={edit}
      onRemove={remove}
      removeLabel="Remove key"
    />
  );
}

const replacementRequired = "Your saved API key needs to be replaced.";

function CredentialNotice({ settings, editing }: { settings: DiscoverSettings; editing: boolean }) {
  if (!settings.providers.length) return <p>No web search providers are available.</p>;
  if (!settings.credentials_available) {
    return (
      <p>
        This server cannot use search credentials until the workshop operator sets <code>PROJECT_DISCOVER_KEY</code>.{" "}
        <a className="guide-link" href="https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md">
          Set up Discover →
        </a>
      </p>
    );
  }
  return editing && settings.key_needs_replacement ? <Banner>{replacementRequired}</Banner> : null;
}

function RemoveKeyDialog({ editor, remove, cancel }: { editor: Editor; remove: () => void; cancel: () => void }) {
  const { feedback, busy } = editor;
  return (
    <ConfirmDialog
      title="Remove Discover search key?"
      confirm="Remove key"
      busyConfirm="Removing…"
      notice={feedback?.action === "remove_provider" && feedback.kind === "error" ? feedback.message : null}
      busy={busy}
      onCancel={() => {
        if (!busy) cancel();
      }}
      onConfirm={remove}
    >
      Removing the key disables Discover search. Your communities stay as they are.
    </ConfirmDialog>
  );
}
