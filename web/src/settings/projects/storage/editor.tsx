import { useRef, useState } from "react";
import { Banner, Button } from "../../../ui";
import { useOneAtATime } from "../../../workshop/data/use-one-at-a-time";
import { ScopeBadge } from "../../heading";
import {
  StorageConflict,
  StorageInvalid,
  type StorageLocation,
  type StorageSettings,
  type StorageUpdate,
  type useStorageSettings,
} from "./requests";
import { StorageDialog } from "./storage-dialog";

type EditorProps = { heading: string; settings: StorageSettings } & Pick<
  ReturnType<typeof useStorageSettings>,
  "save" | "reload"
>;

type Feedback = { kind: "saved" | "failed" | "conflict"; message: string; code?: string };

function useStorageEditor({ settings, save, reload }: EditorProps) {
  const [dialog, setDialog] = useState<"add" | StorageLocation>();
  const [feedback, setFeedback] = useState<Feedback>();
  const { busy, run } = useOneAtATime();
  const conflicted = feedback?.kind === "conflict";
  const disabled = busy || conflicted;

  function clear() {
    if (!conflicted) setFeedback(undefined);
  }

  function open(target: "add" | StorageLocation) {
    clear();
    setDialog(target);
  }

  function cancel() {
    if (busy) return;
    clear();
    setDialog(undefined);
  }

  function submit(update: StorageUpdate) {
    if (disabled) return;
    run(async () => {
      clear();
      try {
        await save({ ...update, revision: settings.revision });
        setDialog(undefined);
        setFeedback({ kind: "saved", message: "Storage settings saved." });
      } catch (error) {
        setFeedback(rejection(error, update.action));
      }
    });
  }

  function reloadLatest() {
    run(async () => {
      if (await reload()) {
        setDialog(undefined);
        setFeedback(undefined);
      } else {
        setFeedback({
          kind: "conflict",
          code: "reload_failed",
          message: "Could not reload storage settings. Try again.",
        });
      }
    });
  }

  return { dialog, open, busy, disabled, clear, cancel, submit, feedback, reloadLatest };
}

const invalidMessages: Record<StorageUpdate["action"], string> = {
  add_s3: "Could not test and save the bucket. Check the name, destination and credentials.",
  add_filesystem: "Could not test and save the server folder. Check the name and folder access.",
  rotate: "Could not test and save the bucket credentials. Check both keys and try again.",
  rename: "Could not rename this location. Check the name and try again.",
  make_default: "This location is unavailable. Check its connection before making it the default.",
  remove: "Could not remove this location. Check that it is not the default or in use.",
};

function rejection(error: unknown, action: StorageUpdate["action"]): Feedback {
  if (error instanceof StorageConflict) {
    return {
      kind: "conflict",
      code: "conflict",
      message:
        "Storage settings changed or the location is in use. Reload to discard edits and review the latest settings.",
    };
  }
  if (error instanceof StorageInvalid) {
    return { kind: "failed", code: `${action}_invalid`, message: invalidMessages[action] };
  }
  return { kind: "failed", code: "save_failed", message: "Could not save storage settings. Try again." };
}

function StorageFeedback({ busy, feedback, reloadLatest }: ReturnType<typeof useStorageEditor>) {
  if (busy) return <p role="status">Updating storage settings…</p>;
  if (!feedback) return null;
  if (feedback.kind === "saved") return <p role="status">{feedback.message}</p>;
  return (
    <>
      <Banner code={feedback.code}>{feedback.message}</Banner>
      {feedback.kind === "conflict" && (
        <Button type="button" variant="secondary" onClick={reloadLatest}>
          Reload storage settings
        </Button>
      )}
    </>
  );
}

export function StorageEditor(props: EditorProps) {
  const { heading, settings } = props;
  const title = useRef<HTMLHeadingElement>(null);
  const editor = useStorageEditor(props);
  const { disabled, dialog, submit, open } = editor;
  const canAdd = settings.can_add_s3 || settings.roots.length > 0;
  return (
    <>
      <header>
        <div className="settings-heading-row">
          <h3 id={heading} ref={title} tabIndex={-1}>
            Storage locations
          </h3>
          <ScopeBadge scope="Workshop" />
        </div>
        <p>Choose the default for new projects. A different default won’t move existing files.</p>
      </header>
      <div>
        {settings.locations.map((location) => (
          <LocationRow
            key={location.id}
            location={location}
            disabled={disabled}
            canAddS3={settings.can_add_s3}
            submit={submit}
            manage={() => open(location)}
          />
        ))}
      </div>
      {canAdd && (
        <Button type="button" disabled={disabled} onClick={() => open("add")}>
          Add location
        </Button>
      )}
      <StorageHint hasLocations={settings.locations.length > 0} canAdd={canAdd} />
      {dialog ? (
        <StorageDialog {...editor} settings={settings} target={dialog} fallbackFocus={() => title.current}>
          <StorageFeedback {...editor} />
        </StorageDialog>
      ) : (
        <StorageFeedback {...editor} />
      )}
    </>
  );
}

function StorageHint({ hasLocations, canAdd }: { hasLocations: boolean; canAdd: boolean }) {
  return (
    <p className="hint">
      {hasLocations
        ? "A location in use cannot be removed or pointed at a different destination."
        : "No storage locations are configured."}
      {!canAdd && " No new server folders or S3 connections are available. Contact the workshop operator to add one."}
    </p>
  );
}

function LocationRow({
  location,
  disabled,
  canAddS3,
  submit,
  manage,
}: {
  location: StorageLocation;
  disabled: boolean;
  canAddS3: boolean;
  submit: (update: StorageUpdate) => void;
  manage: () => void;
}) {
  const { name, available } = location;
  const testConnection = location.kind === "external" && canAddS3 ? manage : undefined;
  return (
    <fieldset aria-label={name} className="project-storage-row" disabled={disabled}>
      <div>
        <strong>{name}</strong>
        <p className="quiet">{description(location)}</p>
      </div>
      <span>{available ? "Connected" : "Unavailable"}</span>
      <div>
        <DefaultAction location={location} submit={submit} testConnection={testConnection} />
      </div>
      <Button type="button" variant="secondary" onClick={manage}>
        Manage
      </Button>
    </fieldset>
  );
}

function DefaultAction({
  location,
  submit,
  testConnection,
}: {
  location: StorageLocation;
  submit: (update: StorageUpdate) => void;
  testConnection?: (() => void) | undefined;
}) {
  if (location.is_default) return <span className="quiet">Default</span>;
  if (location.available) {
    return (
      <Button type="button" className="link" onClick={() => submit({ action: "make_default", id: location.id })}>
        Make default
      </Button>
    );
  }
  if (!testConnection) return null;
  return (
    <Button type="button" className="link" onClick={testConnection}>
      Test connection
    </Button>
  );
}

function description({ kind, root }: StorageLocation) {
  switch (kind) {
    case "bundled":
      return "RustFS · Bundled";
    case "managed":
      return "S3-compatible · Deployment managed";
    case "filesystem":
      return root ? `Filesystem · ${root}` : "Filesystem";
    case "external":
      return "S3-compatible · Private bucket";
  }
}
