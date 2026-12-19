import { useId } from "react";
import { Button } from "../../../ui";
import { ScopeBadge } from "../../heading";
import { StorageEditor } from "./editor";
import type { useStorageSettings } from "./requests";
import "./storage.css";

export function StoragePanel({ storage }: { storage: ReturnType<typeof useStorageSettings> }) {
  const heading = useId();
  return (
    <section className="card project-storage" aria-labelledby={heading}>
      {storage.data ? (
        <StorageEditor heading={heading} settings={storage.data} save={storage.save} reload={storage.reload} />
      ) : (
        <>
          <div className="settings-heading-row">
            <h3 id={heading}>Storage locations</h3>
            <ScopeBadge scope="Workshop" />
          </div>
          {storage.isFetching ? (
            <p role="status">Loading storage settings…</p>
          ) : (
            <div>
              <p role="status">Could not load storage settings.</p>
              <Button type="button" variant="secondary" onClick={() => void storage.reload()}>
                Retry storage settings
              </Button>
            </div>
          )}
        </>
      )}
    </section>
  );
}
