import { type ReactNode, useState } from "react";
import { Button, Field } from "../../../ui";
import { SettingsDialog } from "../../settings-dialog";
import { ConnectionForm, type ConnectionProps } from "./connection";
import type { StorageLocation } from "./requests";

type DialogProps = ConnectionProps & {
  target: "add" | StorageLocation;
  fallbackFocus: () => HTMLElement | null;
  children: ReactNode;
};

export function StorageDialog({ target, children, fallbackFocus, ...editor }: DialogProps) {
  const [removing, setRemoving] = useState(false);
  const { cancel, busy, disabled, submit, clear } = editor;
  const action = removing ? "Remove" : "Manage";
  const heading = target === "add" ? "Connect a storage location" : `${action} ${target.name}`;
  return (
    <SettingsDialog
      className="storage-dialog"
      heading={heading}
      busy={busy}
      onCancel={cancel}
      fallbackFocus={fallbackFocus}
    >
      {target === "add" ? (
        <ConnectionForm {...editor} />
      ) : removing ? (
        <>
          <p>Remove this location from the workshop? It will no longer be available for new projects.</p>
          <div className="project-storage-actions">
            <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
              Cancel
            </Button>
            <Button
              type="button"
              className="danger"
              disabled={disabled}
              onClick={() => submit({ action: "remove", id: target.id })}
            >
              Remove
            </Button>
          </div>
        </>
      ) : (
        <ManageLocation
          {...editor}
          location={target}
          remove={() => {
            clear();
            setRemoving(true);
          }}
        />
      )}
      {children}
    </SettingsDialog>
  );
}

type ManageProps = ConnectionProps & { location: StorageLocation; remove: () => void };

function RenameLocation({ location, disabled, submit, clear }: Omit<ManageProps, "remove">) {
  const [name, setName] = useState(location.name);
  const changed = name.trim() !== "" && name.trim() !== location.name;
  return (
    <form
      className="project-storage-form storage-rename"
      onSubmit={(event) => {
        event.preventDefault();
        if (changed) submit({ action: "rename", id: location.id, name: name.trim() });
      }}
    >
      <Field
        label="Name"
        value={name}
        required
        disabled={disabled}
        onChange={(event) => {
          setName(event.target.value);
          clear();
        }}
      />
      <Button type="submit" variant="secondary" disabled={disabled || !changed}>
        Rename
      </Button>
    </form>
  );
}

function ManageLocation({ location, remove, ...editor }: ManageProps) {
  const { settings, disabled, busy, cancel } = editor;
  const editable = location.kind === "external" || location.kind === "filesystem";
  const removable = editable && !location.in_use && !location.is_default;
  return (
    <>
      <RenameLocation {...editor} location={location} />
      {!editable && (
        <p>Your deployment manages this location and its credentials. You can change its name, but cannot remove it.</p>
      )}
      {location.kind === "external" &&
        (settings.can_add_s3 ? (
          <ConnectionForm {...editor} location={location} />
        ) : (
          <p>Ask the workshop operator to configure credential encryption before replacing the keys.</p>
        ))}
      {editable && location.is_default && <p>Choose another default before removing this location.</p>}
      {editable && location.in_use && (
        <p>Move existing projects and wait for transfers to finish before removing this location.</p>
      )}
      <div className="project-storage-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
        {removable && (
          <Button type="button" className="link danger" disabled={disabled} onClick={remove}>
            Remove location
          </Button>
        )}
      </div>
    </>
  );
}
