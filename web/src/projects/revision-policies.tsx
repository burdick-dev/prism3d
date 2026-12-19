import { lazy, Suspense, useId, useState } from "react";
import { Button } from "../ui";
import type { StorageLocation } from "./data/library-api";
import "./revision-policies.css";

const Editor = lazy(() => import("./policies/editor"));

export function RevisionPolicies({ locations }: { locations: StorageLocation[] }) {
  const [open, setOpen] = useState(false);
  const panel = useId();
  return (
    <div className="revision-policies">
      <Button
        type="button"
        variant="secondary"
        aria-expanded={open}
        aria-controls={panel}
        onClick={() => setOpen(!open)}
      >
        Revision policies
      </Button>
      <div id={panel}>
        {open && (
          <Suspense fallback={<p role="status">Loading revision policies…</p>}>
            <Editor locations={locations} />
          </Suspense>
        )}
      </div>
    </div>
  );
}
