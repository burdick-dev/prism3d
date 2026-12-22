import { useState } from "react";
import { appHref } from "../../app-path";
import { Banner, Button } from "../../ui";
import { Calibrate } from "./calibration";
import { Comparison } from "./comparison";
import { type Calibration, failure, hasCalibration, type PlateAction, useCalibration, usePlateAction } from "./data";
import { References } from "./references";
import "./plate-check.css";

function Problem({ error, reload }: { error: Error; reload?: () => void }) {
  const { code, message } = failure(error);
  return (
    <Banner code={code}>
      {message}{" "}
      {reload && (
        <Button variant="secondary" onClick={reload}>
          Reload
        </Button>
      )}
    </Banner>
  );
}

export function PlateCheck({ printerId }: { printerId: string }) {
  const { data, isFetching, error, refetch } = useCalibration(printerId);
  const reload = () => void refetch();
  return (
    <div className="plate-check">
      <header>
        <p>
          <a href={appHref("/")} aria-label="Back to Printers">
            Printers
          </a>
          {data && `   /   ${data.name}   /   Camera`}
        </p>
        <div className="plate-title">
          <h1>Plate check</h1>
          <span>Advisory only</span>
        </div>
        <p>Compare a fresh view with an empty plate. Always inspect the printer in person before starting.</p>
      </header>
      {isFetching && <p role="status">Loading plate check…</p>}
      {!isFetching && error && <Problem error={error} reload={reload} />}
      {!isFetching && !error && data && <Session key={printerId} printerId={printerId} data={data} reload={reload} />}
    </div>
  );
}

function ActionStatus({ action }: { action: PlateAction }) {
  if (action.error) return <Problem error={action.error} />;
  if (action.busy) return <p role="status">Working…</p>;
  return action.saved && <p role="status">{action.saved}</p>;
}

function Session({ printerId, data, reload }: { printerId: string; data: Calibration; reload: () => void }) {
  const canCheck = hasCalibration(data);
  const [editing, setEditing] = useState(!canCheck);
  const action = usePlateAction(printerId, data.revision);
  if (action.error && action.needsReload) return <Problem error={action.error} reload={reload} />;

  function switchMode(next: boolean) {
    if (next === editing) return;
    action.reset();
    setEditing(next);
  }
  const advisory = (
    <p className="plate-advisory">
      No machine actions. This check cannot mark the plate cleared, start a job, or pause a printer.
    </p>
  );
  return (
    <>
      <fieldset className="plate-buttons" aria-label="Plate check mode">
        <Button
          aria-pressed={!editing}
          variant={editing ? "secondary" : "primary"}
          disabled={!canCheck || action.busy}
          onClick={() => switchMode(false)}
        >
          Check plate
        </Button>
        <Button
          aria-pressed={editing}
          variant={editing ? "primary" : "secondary"}
          disabled={action.busy}
          onClick={() => switchMode(true)}
        >
          Calibration
        </Button>
      </fieldset>
      <ActionStatus action={action} />
      <div className="plate-layout">
        {editing ? (
          <Calibrate key={data.revision} data={data} action={action}>
            {advisory}
          </Calibrate>
        ) : (
          <Comparison data={data} action={action}>
            <References data={data} action={action} editing={false} />
            {advisory}
          </Comparison>
        )}
      </div>
    </>
  );
}
