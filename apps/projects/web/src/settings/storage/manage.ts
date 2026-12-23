import { html, nothing } from "lit";
import { button, field } from "../ui";
import { connectionForm } from "./connection";
import type { StorageLocation } from "./data";
import { emptyBucket } from "./draft";
import type { StorageDraft, StorageEditor } from "./editor";

type ManageDraft = Extract<StorageDraft, { target: "manage" }>;

export function storageDialogHeading(draft: StorageDraft) {
  if (draft.target === "add") return "Connect a storage location";
  return `${draft.removing ? "Remove" : "Manage"} ${draft.location.name}`;
}

export function storageDialogBody(draft: StorageDraft, editor: StorageEditor) {
  if (draft.target === "add") return connectionForm(draft, editor);
  if (draft.removing) return confirmRemoval(draft, editor);
  const blockers = removalBlockers(draft.location);
  return html`
    ${renameForm(draft, editor)}
    ${rotationForm(draft, editor)}
    ${blockers.map((message) => html`<p>${message}</p>`)}
    <div class="projects-settings-storage-actions">
      ${button("Cancel", editor.cancel, { variant: "secondary", disabled: editor.busy })}
      ${
        blockers.length === 0
          ? button(
              "Remove location",
              () => {
                draft.bucket = { name: "", ...emptyBucket };
                draft.removing = true;
                editor.change();
              },
              { variant: "link danger", disabled: editor.disabled },
            )
          : nothing
      }
    </div>
  `;
}

function renameForm(draft: ManageDraft, editor: StorageEditor) {
  const { location, name, settings } = draft;
  const trimmed = name.trim();
  const changed = trimmed !== "" && trimmed !== location.name;
  return html`
    <form class="projects-settings-storage-form projects-settings-storage-rename" @submit=${(event: SubmitEvent) => {
      event.preventDefault();
      if (changed) editor.submit({ action: "rename", id: location.id, name: trimmed }, settings.revision);
    }}>
      ${field(
        "Name",
        name,
        (value) => {
          draft.name = value;
          editor.change();
        },
        { required: true, disabled: editor.disabled },
      )}
      ${button("Rename", undefined, { type: "submit", variant: "secondary", disabled: editor.disabled || !changed })}
    </form>
  `;
}

function rotationForm(draft: ManageDraft, editor: StorageEditor) {
  if (draft.location.kind !== "external") return nothing;
  return draft.settings.can_add_s3
    ? connectionForm(draft, editor)
    : html`<p>Ask the workshop operator to configure credential encryption before replacing the keys.</p>`;
}

function removalBlockers(location: StorageLocation) {
  if (location.kind !== "external" && location.kind !== "filesystem") {
    return [
      "Your deployment manages this location and its credentials. You can change its name, but cannot remove it.",
    ];
  }
  const blockers: string[] = [];
  if (location.is_default) blockers.push("Choose another default before removing this location.");
  if (location.in_use) {
    blockers.push("Move existing projects and wait for transfers to finish before removing this location.");
  }
  return blockers;
}

function confirmRemoval(draft: ManageDraft, editor: StorageEditor) {
  const remove = () => editor.submit({ action: "remove", id: draft.location.id }, draft.settings.revision);
  return html`
    <p>Remove this location from the workshop? It will no longer be available for new projects.</p>
    <div class="projects-settings-storage-actions">
      ${button("Cancel", editor.cancel, { variant: "secondary", disabled: editor.busy })}
      ${button("Remove", remove, { variant: "danger", disabled: editor.disabled })}
    </div>
  `;
}
