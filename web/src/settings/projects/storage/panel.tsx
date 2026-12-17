import { useId } from "react";
import { Button } from "../../../ui";
import { StorageEditor } from "./editor";
import type { StorageSettings, useStorageSettings } from "./requests";
import "./storage.css";

const modeLabels: Record<StorageSettings["mode"], string> = {
  bundled: "Bundled storage (private RustFS bucket)",
  external: "External bucket",
  managed: "Managed",
  unavailable: "Unavailable",
};

export function StoragePanel({ storage }: { storage: ReturnType<typeof useStorageSettings> }) {
  const heading = useId();
  const { data } = storage;
  return (
    <section className="card project-storage" aria-labelledby={heading}>
      <header>
        <h3 id={heading}>Storage</h3>
        <p className="quiet">Project files use one storage destination for the whole workshop.</p>
      </header>
      {data ? (
        <StorageDetails settings={data} storage={storage} />
      ) : storage.isFetching ? (
        <p role="status">Loading storage settings…</p>
      ) : (
        <>
          <p role="status">Could not load storage settings.</p>
          <div>
            <Button type="button" variant="secondary" onClick={() => void storage.reload()}>
              Retry storage settings
            </Button>
          </div>
        </>
      )}
    </section>
  );
}

function StorageDetails({
  settings,
  storage,
}: {
  settings: StorageSettings;
  storage: ReturnType<typeof useStorageSettings>;
}) {
  const readOnly = readOnlyReason(settings);
  return (
    <>
      <p>Current storage: {modeLabels[settings.mode]}</p>
      {readOnly ? (
        <p className="quiet" role="status">
          {readOnly}
        </p>
      ) : (
        <>
          <p className="quiet">
            {settings.destination_locked
              ? "Storage is locked after the first import because there is no file migration. You can replace credentials for the same destination."
              : lockExplanation}
          </p>
          <StorageEditor settings={settings} save={storage.save} reload={storage.reload} />
        </>
      )}
    </>
  );
}

const lockExplanation =
  "You can change the destination before the first import. After that it is locked because there is no file migration.";

function readOnlyReason({ mode, can_configure, destination_locked }: StorageSettings) {
  if (mode === "managed") return "Project storage is managed by your deployment, not in Settings.";
  if (!can_configure) {
    return mode === "unavailable"
      ? "No project storage is configured. Storage settings are disabled for this deployment."
      : "Storage settings are disabled for this deployment.";
  }
  if (destination_locked && mode !== "external") {
    return "Storage is locked after the first import because there is no file migration.";
  }
  return null;
}
