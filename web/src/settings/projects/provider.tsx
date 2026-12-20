import { useEffect, useId, useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import type { DiscoverConnectionStatus, DiscoverSettings } from "../../projects/data/api";
import { Banner } from "../../ui";
import { ScopeBadge } from "../heading";
import { ConnectionSummary } from "../saved-connection";
import type { ProviderSubmission } from "./provider-draft";
import { ProviderForm } from "./provider-form";
import { testFailed, type useEditor } from "./use-editor";
import "./provider.css";

type Editor = ReturnType<typeof useEditor>;
type Props = { settings: DiscoverSettings; editor: Editor };
type Check = { provider: string; previous?: DiscoverConnectionStatus; status: DiscoverConnectionStatus };

export function SearchProvider({ settings, editor }: Props) {
  const [editing, setEditing] = useState(false);
  const [removing, setRemoving] = useState(false);
  const { check, clearCheck, test } = useProviderCheck(settings, editor);
  const heading = useRef<HTMLHeadingElement>(null);
  const [focusRequest, focusHeading] = useState(0);
  const headingId = useId();
  const summary = settings.has_api_key && !editing;

  useEffect(() => {
    if (focusRequest) heading.current?.focus();
  }, [focusRequest]);

  function closeForm() {
    setEditing(false);
    focusHeading((request) => request + 1);
  }

  async function submit(draft: ProviderSubmission) {
    const passed = draft.action === "test_saved" ? await test(draft.provider, false) : await editor.save(draft);
    if (!passed) return;
    if (draft.action === "save_provider") clearCheck();
    closeForm();
  }

  async function remove() {
    if (!(await editor.save({ action: "remove_provider" }))) return;
    clearCheck();
    setRemoving(false);
    focusHeading((request) => request + 1);
  }

  function edit() {
    editor.clear();
    setEditing(true);
  }

  return (
    <section className="settings-card discover-provider" aria-labelledby={headingId}>
      <header>
        <div className="settings-heading-row">
          <h3 id={headingId} ref={heading} tabIndex={-1} aria-describedby={summary ? `${headingId}-status` : undefined}>
            {editing ? "Edit Discover search" : "Discover search"}
          </h3>
          <ScopeBadge scope="Your profile" />
        </div>
        <p>
          {editing
            ? "Change the provider or replace the key. Changing the provider needs a key for the new provider."
            : "Choose how Discover searches the web for your profile."}
        </p>
      </header>
      <CredentialNotice settings={settings} editing={editing} />
      {summary ? (
        <ProviderSummary
          statusId={`${headingId}-status`}
          settings={settings}
          editor={editor}
          check={check}
          test={test}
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

  async function test(provider: string, reportFailure = true) {
    if (editor.busy) return false;
    const passed = await editor.test(provider);
    if (!passed && !reportFailure) return false;

    // A newer server status wins. If it did not change (for example, a
    // request never reached the service), show this attempt's outcome.
    const checked_at = new Date().toISOString();
    const status: DiscoverConnectionStatus = passed
      ? { state: "connected", checked_at }
      : { state: "not_connected", checked_at, reason: testFailed };
    setCheck({ provider, previous: settings.status, status });
    return passed;
  }

  return { check, test, clearCheck: () => setCheck(undefined) };
}

function ProviderSummary({
  statusId,
  settings,
  editor,
  check,
  test,
  edit,
  remove,
}: Props & {
  statusId: string;
  check?: Check;
  test: (provider: string) => Promise<boolean>;
  edit: () => void;
  remove: () => void;
}) {
  const { provider } = settings;
  const status =
    check && check.provider === provider && check.previous === settings.status ? check.status : settings.status;
  const name = settings.providers.find(({ id }) => id === provider)?.name ?? provider ?? "Unavailable";

  return (
    <ConnectionSummary
      statusId={statusId}
      status={
        status ??
        (settings.key_needs_replacement
          ? { state: "not_connected", reason: replacementRequired }
          : { state: "unchecked" })
      }
      testing={editor.operation === "test_provider"}
      busy={editor.busy}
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
      onTest={() => {
        if (provider) void test(provider);
      }}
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
