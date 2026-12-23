import { html, nothing } from "lit";
import { button, field } from "../ui";
import type { StorageUpdate } from "./data";
import { type BucketDraft, connectionUpdate, emptyBucket } from "./draft";
import type { StorageDraft, StorageEditor } from "./editor";

type AddDraft = Extract<StorageDraft, { target: "add" }>;
type ChangeBucket = (values: Partial<BucketDraft>) => void;

export function connectionForm(draft: StorageDraft, editor: StorageEditor) {
  const update = connectionAction(draft);
  const change: ChangeBucket = (values) => {
    draft.bucket = { ...draft.bucket, ...values };
    editor.change();
  };
  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (update) editor.submit(update, draft.settings.revision);
  };
  return html`
    <form class="projects-settings-storage-form" @submit=${submit} autocomplete="off">
      <fieldset class="projects-settings-storage-fields" ?disabled=${editor.disabled}>
        ${
          draft.target === "add"
            ? addConnectionFields(draft, change, () => editor.change())
            : externalFields(draft, change)
        }
      </fieldset>
      <div class="projects-settings-storage-actions">
        ${button("Test and save", undefined, { type: "submit", disabled: !update || editor.disabled })}
        ${draft.target === "add" ? button("Cancel", editor.cancel, { variant: "secondary", disabled: editor.busy }) : nothing}
      </div>
    </form>
  `;
}

function connectionAction(draft: StorageDraft) {
  if (draft.target === "manage") return connectionUpdate(draft.bucket, draft.location.id);
  return draft.filesystem ? folderUpdate(draft.bucket.name, draft.root) : connectionUpdate(draft.bucket);
}

function addConnectionFields(draft: AddDraft, change: ChangeBucket, changed: () => void) {
  const { can_add_s3, roots } = draft.settings;
  const chooseRoot = (root: string) => {
    draft.root = root;
    changed();
  };
  return html`
    ${can_add_s3 && roots.length > 0 ? choices(draft, change) : nothing}
    ${field("Name", draft.bucket.name, (name) => change({ name }), { required: true })}
    ${draft.filesystem ? serverFolder(roots, draft.root, chooseRoot) : externalFields(draft, change)}
  `;
}

function folderUpdate(value: string, root: string): StorageUpdate | null {
  const name = value.trim();
  return name && root ? { action: "add_filesystem", name, root } : null;
}

function choices(draft: AddDraft, change: ChangeBucket) {
  const choice = (label: string, folder: boolean) => {
    const active = folder === draft.filesystem;
    return html`
      <button
        type="button"
        class="btn ${active ? "" : "secondary"}"
        aria-pressed=${active ? "true" : "false"}
        @click=${() => {
          if (draft.filesystem === folder) return;
          draft.filesystem = folder;
          change(emptyBucket);
        }}
      >${label}</button>
    `;
  };
  return html`<div class="projects-settings-storage-actions">
    ${choice("Filesystem", true)}
    ${choice("S3-compatible", false)}
  </div>`;
}

function serverFolder(roots: string[], root: string, choose: (value: string) => void) {
  return html`
    <label class="projects-settings-storage-folder">
      Server folder
      <select class="projects-settings-storage-select" @change=${(event: Event) => {
        if (event.currentTarget instanceof HTMLSelectElement) choose(event.currentTarget.value);
      }}>
        ${roots.map((value) => html`<option value=${value} .selected=${value === root}>${value}</option>`)}
      </select>
    </label>
    <p class="hint projects-settings-storage-hint">Only folders configured on the Projects server appear here. This is not a folder on your computer.</p>
  `;
}

function externalFields(draft: StorageDraft, change: ChangeBucket) {
  const { bucket } = draft;
  const rotation = draft.target === "manage";
  const destination = rotation ? draft.location.external : bucket;
  return html`
    ${
      rotation
        ? html`<p class="projects-settings-storage-instruction">Enter both new keys to replace credentials for this location. The destination won’t change.</p>`
        : nothing
    }
    ${destination ? destinationFields(destination, rotation, change) : nothing}
    ${field("Access key ID", bucket.access_key_id, (access_key_id) => change({ access_key_id }), {
      type: "password",
      autocomplete: "new-password",
      required: true,
    })}
    ${field("Secret access key", bucket.secret_access_key, (secret_access_key) => change({ secret_access_key }), {
      type: "password",
      autocomplete: "new-password",
      required: true,
    })}
    <p class="hint projects-settings-storage-hint">
      Prism3D tests access before saving. Your browser never connects to the bucket. Keys are encrypted on the server
      and never shown again.
    </p>
  `;
}

function destinationFields(
  destination: NonNullable<Extract<StorageDraft, { target: "manage" }>["location"]["external"]>,
  readOnly: boolean,
  change: ChangeBucket,
) {
  return html`
    ${field("Endpoint (optional)", destination.endpoint ?? "", (endpoint) => change({ endpoint }), {
      type: "url",
      readOnly,
      ...(readOnly ? {} : { hint: "Leave blank for Amazon S3." }),
    })}
    ${field("Bucket", destination.bucket, (bucket) => change({ bucket }), { required: true, readOnly })}
    ${field("Region", destination.region, (region) => change({ region }), { required: true, readOnly })}
  `;
}
