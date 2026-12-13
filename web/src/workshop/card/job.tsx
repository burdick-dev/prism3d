import "./job.css";
import { clockAt, doneAt, duration } from "../data/card-text";
import { noDetails, plateAndLayer } from "../data/details";
import { errorDetail, levelLabel, panelError, RAN_OUT } from "../data/errors";
import { formatLeft, type Printer, progressPercent, type Reach, secondsLeft } from "../data/printers";
import type { Outcome } from "../data/requests";
import { ErrorPanel } from "./error-panel";
import { EndedHeadline, endedDetail, isEnded, PlatePrompt } from "./job-end";
import { heldLine, pausedHeadline } from "./job-paused";
import { PlateImage } from "./plate-image";

const running: Reach[] = ["printing", "paused"];

/**
 * The job (Figma card, top section, and Event workflows): the state with its dot and the progress
 * beside it, or the step count while preparing; a headline, which is the time left while printing,
 * the step while preparing, or when and where a paused job paused or an ended one stopped; the job's name on one line, whole in its title, beside the
 * slicer's plate image when there is one; a detail line; the bar, in the state's color; a Stop or
 * Act error's panel; and, after a job ends, Plate cleared. Offline, it is the last job Prism3D saw, timed by when it last heard
 * from the printer; for a minute after the printer is back, or its job resumes, the detail says so.
 */
export function CardJob({
  printer,
  state,
  onPlateCleared,
  printTotal,
}: {
  printer: Printer;
  state: Reach;
  printTotal?: string;
  /** Says the plate is clear; without it the prompt is not offered. */
  onPlateCleared?: () => Promise<Outcome>;
}) {
  const progress = progressPercent(printer);
  const error = panelError(printer, state);
  const preparing = state === "printing" ? printer.details?.preparing : null;
  const name = printer.job_name?.trim();
  return (
    <section className="job-block" aria-label="Job">
      <StateLine printer={printer} state={state} progress={progress} preparing={preparing} />
      <Headline printer={printer} state={state} preparing={preparing} />
      <JobLine printer={printer} state={state} name={name} preparing={!!preparing} />
      {printTotal ? <p className="job-detail">{printTotal}</p> : null}
      <JobBar progress={progress} preparing={!!preparing} />
      {error ? <ErrorPanel error={{ ...error, detail: errorDetail(printer, error) }} /> : null}
      {isEnded(state) && onPlateCleared ? <PlatePrompt onPlateCleared={onPlateCleared} /> : null}
      <p className="visually-hidden" role="status">
        {announced(printer, state)}
      </p>
    </section>
  );
}

/** The state with its dot, then the progress, the step count while preparing, or since when it is offline. */
function StateLine({
  printer,
  state,
  progress,
  preparing,
}: {
  printer: Printer;
  state: Reach;
  progress: number | null;
  preparing?: string | null;
}) {
  const step = printer.details?.preparing_step;
  return (
    <p className="job-state">
      <span className={`state ${state}`}>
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
function JobBar({ progress, preparing }: { progress: number | null; preparing: boolean }) {
  if (preparing) return <Bar />;
  return progress != null ? <Bar progress={progress} /> : null;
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
  if (state === "offline") return <WasHeadline printer={printer} />;
  if (state === "paused" && panelError(printer, state)?.message === RAN_OUT) {
    return (
      <p className="job-left">
        <strong>Waiting for filament</strong>
      </p>
    );
  }
  const paused = state === "paused" ? pausedHeadline(printer) : null;
  if (paused) return paused;
  const left = secondsLeft(printer);
  if (left == null) return null;
  return (
    <p className="job-left">
      <strong>{formatLeft(left)}</strong> <span>{doneAt(left)}</span>
    </p>
  );
}

/** Offline mid-job: "Was printing · 42%", what the printer was last seen doing. */
function WasHeadline({ printer }: { printer: Printer }) {
  const job = printer.job_state;
  if (job !== "printing" && job !== "paused") return null;
  const progress = printer.job_progress == null ? null : Math.round(printer.job_progress * 100);
  return (
    <p className="job-left was">
      <strong>
        Was {job}
        {progress != null ? ` · ${progress}%` : null}
      </strong>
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
      <JobDetail printer={printer} state={state} preparing={preparing} />
    </>
  );
  const image = printer.plate_image;
  if (!name || !image || !(running.includes(state) || isEnded(state) || state === "offline")) return lines;
  return (
    <div className="job-with-image">
      <PlateImage printerId={printer.id} image={image} name={name} />
      <div>{lines}</div>
    </div>
  );
}

function JobName({ name, state }: { name?: string; state: Reach }) {
  if (state === "offline")
    return name ? (
      <p className="job" title={name}>
        {name}
      </p>
    ) : null;
  if (state === "idle" || !name) return <p className="job-note">Ready to print</p>;
  return (
    <p className="job" title={name}>
      {name}
    </p>
  );
}

/**
 * The detail line: a connection or resume notice, else when the door opened, else the usual line,
 * which for a preparing job is when it started. The notice is announced from the job's status region,
 * which stays in place.
 */
function JobDetail({ printer, state, preparing }: { printer: Printer; state: Reach; preparing: boolean }) {
  const usual = preparing ? started(printer) : lasting(printer, state);
  const detail = passing(printer, state) ?? doorOpened(printer, state) ?? usual;
  return detail ? <p className="job-detail">{detail}</p> : null;
}

/**
 * What the printer is doing about its connection, or what just happened: trying to reconnect,
 * back online, or resumed. The service sends the last two only for their minute.
 */
function passing(printer: Printer, state: Reach) {
  if (state === "offline") {
    const since = printer.offline_since;
    return since == null ? "Trying to reconnect" : `Trying to reconnect · last seen ${clockAt(since)}`;
  }
  if (printer.offline_for != null) return `Back online · offline for ${duration(printer.offline_for)}`;
  if (state === "printing" && printer.resumed_at != null && printer.paused_for != null) {
    return `Resumed ${clockAt(printer.resumed_at)} · paused for ${duration(printer.paused_for)}`;
  }
  return null;
}

/**
 * What the job's status region says: the panel's error with its level, which a passing notice such
 * as Back online does not hold back, else the passing notice, else when the door opened.
 */
function announced(printer: Printer, state: Reach) {
  const error = panelError(printer, state);
  if (error) return `${levelLabel[error.level]}: ${error.title}`;
  return passing(printer, state) ?? doorOpened(printer, state);
}

/** "Door opened 19:21", while the door of a running job stays open (Figma, Door opens during a print). */
function doorOpened(printer: Printer, state: Reach) {
  const at = printer.door_opened_at;
  return at != null && running.includes(state) ? `Door opened ${clockAt(at)}` : null;
}

/** "Started 18:35": when Prism3D first saw a preparing job. */
function started(printer: Printer) {
  return printer.job_started_at != null ? `Started ${clockAt(printer.job_started_at)}` : null;
}

/**
 * The usual line: how an ended job ended, whether a paused job's nozzle is held hot, or the plate
 * and layer of a running one.
 */
function lasting(printer: Printer, state: Reach) {
  if (isEnded(state)) return endedDetail(printer, state);
  if (state === "paused") return heldLine(printer) ?? plateAndLayer(printer.details ?? noDetails);
  return running.includes(state) ? plateAndLayer(printer.details ?? noDetails) : null;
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
