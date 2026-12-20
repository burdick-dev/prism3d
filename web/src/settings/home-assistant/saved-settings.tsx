import { type ReactNode, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner } from "../../ui";
import { ConnectionSummary } from "../saved-connection";
import { SensorBindings } from "./sensor-bindings";
import type { useConnection } from "./use-connection";

type Editor = ReturnType<typeof useConnection>;

export function SavedSettings({
  url,
  editor,
  notice,
  statusId,
}: {
  url: string;
  editor: Editor;
  notice: ReactNode;
  statusId: string;
}) {
  const { pending, status, readError } = editor;
  const [showRemove, setShowRemove] = useState(false);
  const [removeError, setRemoveError] = useState<string | null>(null);
  const checking = pending === "test" || status.state === "checking";
  const canBrowse = !readError && (status.state === "connected" || status.state === "unchecked");

  function closeRemove() {
    if (pending === "remove") return;
    setShowRemove(false);
    setRemoveError(null);
  }

  return (
    <>
      <ConnectionSummary
        status={status}
        statusId={statusId}
        testing={checking}
        busy={pending !== null}
        showBolt
        details={<ConnectionDetails url={url} />}
        notice={notice ?? <StatusNotice state={status.state} />}
        onTest={editor.test}
        onEdit={editor.edit}
        onRemove={() => setShowRemove(true)}
        removeLabel="Remove connection"
      />
      <SensorBindings canAdd={canBrowse} testing={pending !== null || checking} />
      {showRemove ? (
        <ConfirmDialog
          title="Remove connection?"
          confirm="Remove connection"
          busyConfirm="Removing…"
          notice={removeError}
          busy={pending === "remove"}
          onCancel={closeRemove}
          onConfirm={() => {
            setRemoveError(null);
            editor.remove(setRemoveError);
          }}
        >
          Remove the saved Home Assistant address and token from Prism3D? Nothing is changed in Home Assistant.
        </ConfirmDialog>
      ) : null}
    </>
  );
}

function StatusNotice({ state }: { state: Editor["status"]["state"] }) {
  if (state === "disconnected") {
    return (
      <Banner>
        Sensor readings and plug controls from Home Assistant may be unavailable. Prism3D keeps trying to reconnect;
        nothing needs to be saved again.
      </Banner>
    );
  }
  if (state === "not_connected") {
    return (
      <Banner>
        The saved connection has not been changed. Edit the connection to check the address or replace the token.
      </Banner>
    );
  }
  return null;
}

function ConnectionDetails({ url }: { url: string }) {
  return (
    <dl className="ha-details">
      <div>
        <dt>Home Assistant URL</dt>
        <dd>{url}</dd>
      </div>
      <div>
        <dt>Access token</dt>
        <dd>Saved · never shown again</dd>
      </div>
    </dl>
  );
}
