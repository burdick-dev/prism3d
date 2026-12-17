import { type FormEvent, useState } from "react";
import { Banner, Button, Field } from "../../../ui";
import { useOneAtATime } from "../../../workshop/data/use-one-at-a-time";
import { fromSaved, type StorageChoice, type StorageDraft, storageUpdate } from "./draft";
import { StorageConflict, type StorageSettings, type useStorageSettings } from "./requests";

type Feedback = "saved" | "failed" | "conflict" | "reload-failed";
const reloadRequired: readonly (Feedback | undefined)[] = ["conflict", "reload-failed"];

export function StorageEditor({
  settings,
  save,
  reload,
}: { settings: StorageSettings } & Pick<ReturnType<typeof useStorageSettings>, "save" | "reload">) {
  const [edits, setEdits] = useState<StorageDraft>();
  const [feedback, setFeedback] = useState<Feedback>();
  const { busy, run } = useOneAtATime();
  const draft = edits ?? fromSaved(settings);
  const conflicted = reloadRequired.includes(feedback);
  const update = !conflicted && storageUpdate(settings, draft);
  const external = draft.mode === "external";

  function change(values: Partial<StorageDraft>) {
    setEdits({ ...draft, ...values });
    if (!conflicted) setFeedback(undefined);
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!update) return;
    run(async () => {
      setFeedback(undefined);
      try {
        await save(update);
        setEdits(undefined);
        setFeedback("saved");
      } catch (error) {
        setFeedback(error instanceof StorageConflict ? "conflict" : "failed");
      }
    });
  }

  function reloadLatest() {
    run(async () => {
      if (!(await reload())) {
        setFeedback("reload-failed");
        return;
      }
      setEdits(undefined);
      setFeedback(undefined);
    });
  }

  return (
    <form className="project-storage-form" onSubmit={submit} autoComplete="off">
      <StorageFields busy={busy} draft={draft} change={change} settings={settings} />
      <StorageFeedback feedback={feedback} busy={busy} external={external} />
      <StorageActions
        busy={busy}
        canSave={Boolean(update)}
        external={external}
        reload={conflicted ? reloadLatest : undefined}
      />
    </form>
  );
}

type StorageFieldsProps = {
  draft: StorageDraft;
  change: (values: Partial<StorageDraft>) => void;
  settings: StorageSettings;
};

function StorageFields({ busy, ...fields }: StorageFieldsProps & { busy: boolean }) {
  const { draft, change, settings } = fields;
  return (
    <fieldset disabled={busy} className="project-storage-fields">
      <legend className="project-storage-label">Storage destination</legend>
      {!settings.destination_locked && <StorageChoices mode={draft.mode} choose={(mode) => change({ mode })} />}
      {draft.mode === "external" && <ExternalFields {...fields} />}
    </fieldset>
  );
}

function StorageActions({
  busy,
  canSave,
  external,
  reload,
}: {
  busy: boolean;
  canSave: boolean;
  external: boolean;
  reload?: () => void;
}) {
  return (
    <div className="project-storage-actions">
      <Button type="submit" disabled={busy || !canSave}>
        {external ? "Test and save" : "Save storage"}
      </Button>
      {reload && (
        <Button type="button" variant="secondary" disabled={busy} onClick={reload}>
          Reload storage settings
        </Button>
      )}
    </div>
  );
}

function StorageChoices({ mode, choose }: { mode?: StorageChoice; choose: (mode: StorageChoice) => void }) {
  return (
    <>
      <label className="project-storage-choice">
        <input type="radio" name="storage-mode" checked={mode === "bundled"} onChange={() => choose("bundled")} />
        Use bundled storage
      </label>
      <label className="project-storage-choice">
        <input type="radio" name="storage-mode" checked={mode === "external"} onChange={() => choose("external")} />
        Connect an existing bucket
      </label>
    </>
  );
}

function ExternalFields({ draft, change, settings }: StorageFieldsProps) {
  const readOnly = settings.destination_locked;
  return (
    <>
      <Field
        label="Endpoint (optional)"
        hint="Leave blank for Amazon S3."
        type="url"
        value={draft.endpoint}
        readOnly={readOnly}
        onChange={(event) => change({ endpoint: event.target.value })}
      />
      <Field
        label="Bucket"
        value={draft.bucket}
        required
        readOnly={readOnly}
        onChange={(event) => change({ bucket: event.target.value })}
      />
      <Field
        label="Region"
        value={draft.region}
        required
        readOnly={readOnly}
        onChange={(event) => change({ region: event.target.value })}
      />
      <CredentialStatus settings={settings} />
      <Field
        label="Access key ID"
        type="password"
        autoComplete="new-password"
        value={draft.access_key_id}
        required
        onChange={(event) => change({ access_key_id: event.target.value })}
      />
      <Field
        label="Secret access key"
        type="password"
        autoComplete="new-password"
        value={draft.secret_access_key}
        required
        onChange={(event) => change({ secret_access_key: event.target.value })}
      />
      <p className="quiet">Prism3D tests access before saving. Your browser never connects to the bucket.</p>
    </>
  );
}

function CredentialStatus({ settings }: { settings: StorageSettings }) {
  if (settings.mode !== "external") return null;
  return (
    <p className="quiet">
      {settings.has_credentials
        ? "Credentials are saved. Enter both new keys to replace them."
        : "No usable credentials are saved. Re-enter both keys for the same destination to restore access."}
    </p>
  );
}

function StorageFeedback({ feedback, busy, external }: { feedback?: Feedback; busy: boolean; external: boolean }) {
  if (busy) return <p role="status">Updating storage settings…</p>;
  if (feedback === "saved") return <p role="status">Storage settings saved.</p>;
  if (feedback === "conflict") {
    return (
      <Banner>
        Storage settings changed or the destination is locked. Reload to discard this draft and review the current
        settings.
      </Banner>
    );
  }
  if (feedback === "reload-failed")
    return <Banner>Could not reload storage settings. Your draft is still here.</Banner>;
  if (feedback === "failed") {
    return (
      <Banner>
        {external
          ? "Could not test and save the bucket. Check the destination and credentials and try again."
          : "Could not save bundled storage. Try again."}
      </Banner>
    );
  }
  return null;
}
