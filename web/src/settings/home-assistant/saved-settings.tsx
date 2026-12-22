import { type ReactNode, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { useStandaloneFilament } from "../../filament/host";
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
  const { pending, status } = editor;
  const revision = editor.saved?.revision;
  const [removeRevision, setRemoveRevision] = useState<string>();
  const checking = pending === "test" || status.state === "checking";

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
        onRemove={revision ? () => setRemoveRevision(revision) : undefined}
        removeLabel="Remove connection"
      />
      <SensorBindings connection={{ canAdd: canBrowse(editor), testing: pending !== null || checking }} />
      {removeRevision ? (
        <RemoveConnection revision={removeRevision} editor={editor} close={() => setRemoveRevision(undefined)} />
      ) : null}
    </>
  );
}

function canBrowse({ readError, status }: Editor) {
  return !readError && (status.state === "connected" || status.state === "unchecked");
}

function RemoveConnection({ revision, editor, close }: { revision: string; editor: Editor; close: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const product = useStandaloneFilament() ? "Filament" : "Prism3D";
  const busy = editor.pending === "remove";
  return (
    <ConfirmDialog
      title="Remove connection?"
      confirm="Remove connection"
      busyConfirm="Removing…"
      notice={error}
      busy={busy}
      onCancel={() => {
        if (!busy) close();
      }}
      onConfirm={() => {
        setError(null);
        editor.remove(revision, close, setError);
      }}
    >
      Remove the saved Home Assistant address and token from {product}? Nothing is changed in Home Assistant.
    </ConfirmDialog>
  );
}

function StatusNotice({ state }: { state: Editor["status"]["state"] }) {
  const standalone = useStandaloneFilament();
  if (state === "disconnected") {
    if (standalone) {
      return (
        <Banner>
          Readings from Home Assistant are paused. Your inventory keeps working. Filament keeps trying to reconnect;
          nothing needs to be saved again.
        </Banner>
      );
    }
    return (
      <Banner>
        Sensor readings and plug controls from Home Assistant may be unavailable. Prism3D will keep checking; nothing
        needs to be saved again.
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
