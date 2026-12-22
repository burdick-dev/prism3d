import { clockAt } from "../data/card-text";
import type { Printer, Reach } from "../data/printers";

/** The state with its dot, then the progress, the step count while preparing, or since when it is offline. */
export function StateLine({
  printer,
  state,
  progress,
  preparing,
}: {
  printer: Printer;
  state: Reach;
  progress: number | null;
  preparing?: string | null | undefined;
}) {
  const step = printer.details?.preparing_step;
  return (
    <p className="job-state">
      <span className={`state ${state}`} data-state={state}>
        <i aria-hidden="true" />
        {preparing ? "Preparing" : reachLabel(state)}
      </span>
      {progress != null && !preparing ? <strong>{progress}%</strong> : null}
      {preparing && step ? <strong>{`Step ${step[0]} of ${step[1]}`}</strong> : null}
      {state === "offline" && printer.offline_since != null ? (
        <span className="job-since">since {clockAt(printer.offline_since)}</span>
      ) : null}
    </p>
  );
}

/** The bar: moving while preparing, else the progress when there is one. */
export function JobBar({ progress, preparing }: { progress: number | null; preparing: boolean }) {
  if (preparing) return <Bar />;
  return progress != null ? <Bar progress={progress} /> : null;
}

/** The job's progress; with no progress, a moving segment while the printer prepares. */
function Bar({ progress }: { progress?: number }) {
  if (progress == null) {
    return (
      <div className="bar preparing" role="progressbar" aria-label="Preparing">
        <span />
      </div>
    );
  }
  return (
    <div
      className="bar"
      role="progressbar"
      aria-label="Job progress"
      aria-valuenow={progress}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <span style={{ width: `${progress}%` }} />
    </div>
  );
}

export function reachLabel(state: Reach) {
  switch (state) {
    case "printing":
      return "Printing";
    case "paused":
      return "Paused";
    case "finished":
      return "Finished";
    case "stopped":
      return "Stopped";
    case "failed":
      return "Failed";
    case "offline":
      return "Offline";
    default:
      return "Idle";
  }
}
