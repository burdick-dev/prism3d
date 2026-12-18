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

function dialogHeading(target: DialogProps["target"], removing: boolean) {
  if (target === "add") return "Connect a storage location";
  return `${removing ? "Remove" : "Manage"} ${target.name}`;
}

export function StorageDialog({ target, children, fallbackFocus, ...editor }: DialogProps) {
  const [removing, setRemoving] = useState(false);
  const { cancel, busy, disabled, submit, clear } = editor;
  return (
    <SettingsDialog
      className="storage-dialog"
      heading={dialogHeading(target, removing)}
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

function removalBlockers(location: StorageLocation) {
  if (!["external", "filesystem"].includes(location.kind)) {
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

function ManageLocation({ location, remove, ...editor }: ManageProps) {
  const { settings, disabled, busy, cancel } = editor;
  const blockers = removalBlockers(location);
  return (
    <>
      <RenameLocation {...editor} location={location} />
      {location.kind === "external" &&
        (settings.can_add_s3 ? (
          <ConnectionForm {...editor} location={location} />
        ) : (
          <p>Ask the workshop operator to configure credential encryption before replacing the keys.</p>
        ))}
      {blockers.map((message) => (
        <p key={message}>{message}</p>
      ))}
      <div className="project-storage-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
        {blockers.length === 0 && (
          <Button type="button" className="link danger" disabled={disabled} onClick={remove}>
            Remove location
          </Button>
        )}
      </div>
    </>
  );
}
