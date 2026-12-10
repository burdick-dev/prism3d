import "./job.css";
import { doneAt } from "../data/card-text";
import { noDetails, plateAndLayer } from "../data/details";
import { formatLeft, type Printer, progressPercent, type Reach, secondsLeft } from "../data/printers";
import type { Outcome } from "../data/requests";
import { EndedHeadline, endedDetail, isEnded, PlatePrompt } from "./job-end";
import { PlateImage } from "./plate-image";

const running: Reach[] = ["printing", "paused"];

/**
 * The job (Figma card, top section, and Event workflows): the state with its dot and the progress
 * beside it; a headline, which is the time left while printing, the step while preparing, or when
 * and where an ended job stopped; the job's name on one line, whole in its title, beside the
 * slicer's plate image when there is one; a detail line; the bar, in the state's colour; and, after
 * a job ends, Plate cleared.
 */
export function CardJob({
  printer,
  state,
  onPlateCleared,
}: {
  printer: Printer;
  state: Reach;
  /** Says the plate is clear; without it the prompt is not offered. */
  onPlateCleared?: () => Promise<Outcome>;
}) {
  const progress = progressPercent(printer);
  const preparing = state === "printing" ? printer.details?.preparing : null;
  const name = printer.job_name?.trim();
  return (
    <section className="job-block" aria-label="Job">
      <p className="job-state">
        <span className={`state ${state}`}>
          <i aria-hidden="true" />
          {preparing ? "Preparing" : reachLabel(state)}
        </span>
        {progress != null && !preparing ? <strong>{progress}%</strong> : null}
      </p>
      <Headline printer={printer} state={state} preparing={preparing} />
      <JobLine printer={printer} state={state} name={name} preparing={!!preparing} />
      {preparing ? <Bar /> : progress != null ? <Bar progress={progress} /> : null}
      {isEnded(state) && onPlateCleared ? <PlatePrompt onPlateCleared={onPlateCleared} /> : null}
    </section>
  );
}

function Headline({ printer, state, preparing }: { printer: Printer; state: Reach; preparing?: string | null }) {
  if (preparing) {
    return (
      <p className="job-left">
        <strong>{preparing}</strong>
      </p>
    );
  }
  if (isEnded(state)) return <EndedHeadline printer={printer} state={state} />;
  const left = secondsLeft(printer);
  if (left == null) return null;
  return (
    <p className="job-left">
      <strong>{formatLeft(left)}</strong> <span>{doneAt(left)}</span>
    </p>
  );
}

/** The name and detail line; with a plate image, both sit beside it. */
function JobLine({
  printer,
  state,
  name,
  preparing,
}: {
  printer: Printer;
  state: Reach;
  name?: string;
  preparing: boolean;
}) {
  const lines = (
    <>
      <JobName name={name} state={state} />
      {preparing ? null : <JobDetail printer={printer} state={state} />}
    </>
  );
  const image = printer.plate_image;
  if (!name || !image || !(running.includes(state) || isEnded(state))) return lines;
  return (
    <div className="job-with-image">
      <PlateImage printerId={printer.id} image={image} name={name} />
      <div>{lines}</div>
    </div>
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
  const detail = isEnded(state)
    ? endedDetail(printer, state)
    : running.includes(state)
      ? plateAndLayer(printer.details ?? noDetails)
      : null;
  return detail ? <p className="job-detail">{detail}</p> : null;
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
