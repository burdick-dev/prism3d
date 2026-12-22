import { useEffect, useRef, useState } from "react";
import { Banner } from "../../ui";
import type { FleetPrinter } from "../data/fleet-printer";
import type { PrusaFleet, PrusaPrinter } from "../data/use-prusa-fleet";
import { captureAge, type PrusaPhoto, snapshotRefusals, usePrusaSnapshot } from "../data/use-prusa-snapshot";
import { useSnapshotSource } from "./prusa-connections";
import "./prusa-snapshot.css";

export function useSnapshotControl(printer: FleetPrinter) {
  const binding = useSnapshotSource(printer);
  if (!binding) return null;
  const { id, account_id, revision } = binding.source;
  // A linked local card can keep its workshop ID across changes of account or consent.
  return <Snapshot key={JSON.stringify([id, account_id, revision, binding.fleet.visit])} {...binding} />;
}

const labels = {
  closed: "View snapshot",
  loading: "Loading snapshot…",
  ready: "Refresh snapshot",
  failed: "Retry snapshot",
};

function Snapshot({ source, fleet }: { source: PrusaPrinter; fleet: PrusaFleet }) {
  const { view, request, close, failed } = usePrusaSnapshot(source, fleet);
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <div className="card-camera prusa-snapshot">
      <div className="prusa-snapshot-actions">
        <span>Private · Prusa Connect</span>
        <button type="button" className="link" ref={trigger} onClick={request} disabled={view.state === "loading"}>
          {labels[view.state]}
        </button>
        {view.state !== "closed" && (
          <button
            type="button"
            className="link"
            aria-label="Close snapshot"
            onClick={() => {
              close();
              trigger.current?.focus();
            }}
          >
            Close
          </button>
        )}
      </div>
      {view.state === "ready" && (
        <>
          <div className="camera-feed">
            <img src={view.photo.url} alt="Prusa Connect snapshot" draggable={false} onError={failed} />
          </div>
          <CaptureTime photo={view.photo} />
        </>
      )}
      {view.state === "failed" && <Banner code={view.error}>{snapshotRefusals[view.error]}</Banner>}
    </div>
  );
}

function CaptureTime({ photo }: { photo: PrusaPhoto }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const age = captureAge(photo, now);
  return (
    <div>
      <time dateTime={photo.capturedAt} title={new Date(photo.capturedAt).toLocaleString()}>
        Captured {age.text} ago
      </time>
      {age.stale && (
        <>
          {" "}
          · <strong>Stale</strong>
        </>
      )}
    </div>
  );
}
