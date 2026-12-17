import { useId } from "react";
import { Button } from "../../../ui";
import { StorageEditor } from "./editor";
import type { StorageSettings, useStorageSettings } from "./requests";
import "./storage.css";

const lockedDestination = "Storage is locked after the first import because there is no file migration.";
const modeDetails: Record<StorageSettings["mode"], { label: string; disabledReason?: string; lockedReason?: string }> =
  {
    bundled: { label: "Bundled storage (private RustFS bucket)", lockedReason: lockedDestination },
    external: { label: "External bucket" },
    managed: { label: "Managed" },
    unavailable: {
      label: "Unavailable",
      disabledReason: "No project storage is configured. Storage settings are disabled for this deployment.",
      lockedReason: lockedDestination,
    },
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
      <p>Current storage: {modeDetails[settings.mode].label}</p>
      {readOnly ? (
        <p className="quiet" role="status">
          {readOnly}
        </p>
      ) : (
        <>
          <p className="quiet">
            {settings.destination_locked
              ? `${lockedDestination} You can replace credentials for the same destination.`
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
  const { disabledReason = "Storage settings are disabled for this deployment.", lockedReason } = modeDetails[mode];
  if (!can_configure) return disabledReason;
  return destination_locked ? lockedReason : undefined;
}
