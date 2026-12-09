import "./job.css";
import { doneAt, took } from "../data/card-text";
import { noDetails, plateAndLayer } from "../data/details";
import { formatLeft, type Printer, progressPercent, type Reach, secondsLeft } from "../data/printers";

const running: Reach[] = ["printing", "paused"];

/**
 * The job (Figma card, top section): the state with its dot and the progress beside it; while
 * printing, the time left and when it will be done; the job's name on one line, whole in its
 * title; plate and layer, or how long a finished job took; and the bar, in the state's colour.
 */
export function CardJob({ printer, state }: { printer: Printer; state: Reach }) {
  const progress = progressPercent(printer);
  const left = secondsLeft(printer);
  const name = printer.job_name?.trim();
  return (
    <section className="job-block" aria-label="Job">
      <p className="job-state">
        <span className={`state ${state}`}>
          <i aria-hidden="true" />
          {reachLabel(state)}
        </span>
        {progress != null && state !== "finished" ? <strong>{progress}%</strong> : null}
      </p>
      {left != null ? (
        <p className="job-left">
          <strong>{formatLeft(left)}</strong> <span>{doneAt(left)}</span>
        </p>
      ) : null}
      <JobName name={name} state={state} />
      <JobDetail printer={printer} state={state} />
      {progress != null ? <Bar progress={progress} /> : null}
    </section>
  );
}

function JobName({ name, state }: { name?: string; state: Reach }) {
  if (state === "offline") return <p className="job-note">Not reporting</p>;
  if (state === "idle" || !name) return <p className="job-note">Ready to print</p>;
  return (
    <p className="job" title={name}>
      {name}
    </p>
  );
}

function JobDetail({ printer, state }: { printer: Printer; state: Reach }) {
  if (state === "finished") {
    return printer.print_duration ? <p className="job-detail">{took(printer.print_duration)}</p> : null;
  }
  if (!running.includes(state) && state !== "failed") return null;
  const detail = plateAndLayer(printer.details ?? noDetails);
  return detail ? <p className="job-detail">{detail}</p> : null;
}

function Bar({ progress }: { progress: number }) {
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
    case "failed":
      return "Failed";
    case "offline":
      return "Offline";
    default:
      return "Idle";
  }
}
