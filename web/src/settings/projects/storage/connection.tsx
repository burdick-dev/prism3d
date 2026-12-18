import { type FormEvent, useState } from "react";
import { Button, Field, Select } from "../../../ui";
import { type BucketDraft, connectionUpdate } from "./draft";
import type { StorageLocation, StorageSettings, StorageUpdate } from "./requests";

const emptyBucket = {
  endpoint: "",
  bucket: "",
  region: "us-east-1",
  access_key_id: "",
  secret_access_key: "",
};

export type ConnectionProps = {
  settings: StorageSettings;
  busy: boolean;
  disabled: boolean;
  submit: (update: StorageUpdate) => void;
  cancel: () => void;
  clear: () => void;
};

export function ConnectionForm({
  settings,
  disabled,
  submit,
  cancel,
  clear,
  busy,
  location,
}: ConnectionProps & { location?: StorageLocation }) {
  const { roots, can_add_s3 } = settings;
  const [filesystem, setFilesystem] = useState(!location && roots.length > 0);
  const [root, setRoot] = useState(roots[0]);
  const [draft, setDraft] = useState({ ...emptyBucket, name: "" });
  const name = draft.name.trim();
  const update = filesystem ? folderUpdate(name, root) : connectionUpdate(draft, location?.id);

  function change(values: Partial<BucketDraft>) {
    setDraft({ ...draft, ...values });
    clear();
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (update && !disabled) submit(update);
  }

  return (
    <form className="project-storage-form" onSubmit={save} autoComplete="off">
      <fieldset disabled={disabled} className="project-storage-fields">
        {!location && roots.length && can_add_s3 ? (
          <StorageChoices
            filesystem={filesystem}
            choose={(folder) => {
              if (folder === filesystem) return;
              setFilesystem(folder);
              change(emptyBucket);
            }}
          />
        ) : null}
        {!location && (
          <Field label="Name" value={draft.name} required onChange={(event) => change({ name: event.target.value })} />
        )}
        {filesystem ? (
          <ServerFolder
            roots={roots}
            root={root}
            choose={(value) => {
              setRoot(value);
              clear();
            }}
          />
        ) : (
          <ExternalFields draft={draft} change={change} location={location} />
        )}
      </fieldset>
      <div className="project-storage-actions">
        <Button type="submit" disabled={disabled || !update}>
          Test and save
        </Button>
        {!location && (
          <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
            Cancel
          </Button>
        )}
      </div>
    </form>
  );
}

function folderUpdate(name: string, root: string): StorageUpdate | null {
  return name && root ? { action: "add_filesystem", name, root } : null;
}

function ServerFolder({ roots, root, choose }: { roots: string[]; root: string; choose: (value: string) => void }) {
  return (
    <>
      <Select label="Server folder" value={root} onChange={(event) => choose(event.target.value)}>
        {roots.map((value) => (
          <option key={value} value={value}>
            {value}
          </option>
        ))}
      </Select>
      <p className="hint">
        Only folders configured on the Projects server appear here. This is not a folder on your computer.
      </p>
    </>
  );
}

function StorageChoices({ filesystem, choose }: { filesystem: boolean; choose: (folder: boolean) => void }) {
  return (
    <div className="project-storage-actions">
      <Button
        type="button"
        variant={filesystem ? "primary" : "secondary"}
        aria-pressed={filesystem}
        onClick={() => choose(true)}
      >
        Filesystem
      </Button>
      <Button
        type="button"
        variant={filesystem ? "secondary" : "primary"}
        aria-pressed={!filesystem}
        onClick={() => choose(false)}
      >
        S3-compatible
      </Button>
    </div>
  );
}

type StorageFieldsProps = {
  draft: BucketDraft;
  location?: StorageLocation;
  change: (values: Partial<BucketDraft>) => void;
};

function ExternalFields({ draft, change, location }: StorageFieldsProps) {
  const destination = location ? location.external : draft;
  const readOnly = Boolean(location);
  return (
    <>
      {location && <p>Enter both new keys to replace credentials for this location. The destination won’t change.</p>}
      {destination && (
        <>
          <Field
            label="Endpoint (optional)"
            hint={readOnly ? undefined : "Leave blank for Amazon S3."}
            type="url"
            readOnly={readOnly}
            value={destination.endpoint ?? ""}
            onChange={(event) => change({ endpoint: event.target.value })}
          />
          <Field
            label="Bucket"
            value={destination.bucket}
            required
            readOnly={readOnly}
            onChange={(event) => change({ bucket: event.target.value })}
          />
          <Field
            label="Region"
            value={destination.region}
            required
            readOnly={readOnly}
            onChange={(event) => change({ region: event.target.value })}
          />
        </>
      )}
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
      <p className="hint">
        Prism3D tests access before saving. Your browser never connects to the bucket. Keys are encrypted on the server
        and never shown again.
      </p>
    </>
  );
}
