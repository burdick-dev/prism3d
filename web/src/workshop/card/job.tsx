import "./job.css";
import { clockAt, doneAt, duration } from "../data/card-text";
import { noDetails, plateAndLayer } from "../data/details";
import { errorDetail, levelLabel, panelError, RAN_OUT } from "../data/errors";
import { formatLeft, type Printer, progressPercent, type Reach, secondsLeft } from "../data/printers";
import type { PrusaLink } from "../data/prusa-links";
import type { Outcome } from "../data/requests";
import { EndedHeadline, endedDetail, isEnded, PlatePrompt } from "./job-end";
import { JobFault } from "./job-fault";
import { heldLine, pausedHeadline } from "./job-paused";
import { JobBar, StateLine } from "./job-state";
import { PlateImage } from "./plate-image";
import { PrusaEstimate } from "./prusa-readings";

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
  offerRecovery,
  printTotal,
  link,
}: {
  printer: Printer;
  state: Reach;
  link?: PrusaLink | undefined;
  printTotal?: string | undefined;
  offerRecovery?: boolean;
  /** Says the plate is clear; without it the prompt is not offered. */
  onPlateCleared?: (() => Promise<Outcome>) | undefined;
}) {
  const progress = progressPercent(printer) ?? link?.extra?.progress ?? null;
  const error = panelError(printer, state);
  const preparing = state === "printing" ? printer.details?.preparing : null;
  const name = printer.job_name?.trim();
  return (
    <section className="job-block" aria-label="Job">
      <StateLine printer={printer} state={state} progress={progress} preparing={preparing} />
      <Headline printer={printer} state={state} preparing={preparing} link={link} />
      <JobLine printer={printer} state={state} name={name} preparing={!!preparing} />
      {printTotal ? <p className="job-detail">{printTotal}</p> : null}
      <JobBar progress={progress} preparing={!!preparing} />
      <JobFault
        printer={printer}
        state={state}
        error={error && { ...error, detail: errorDetail(printer, error) }}
        offerRecovery={offerRecovery}
        announcement={announced(printer, state)}
      />
      {isEnded(state) && onPlateCleared ? <PlatePrompt onPlateCleared={onPlateCleared} /> : null}
    </section>
  );
}

function Headline({
  printer,
  state,
  preparing,
  link,
}: {
  printer: Printer;
  state: Reach;
  preparing?: string | null | undefined;
  link?: PrusaLink | undefined;
}) {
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
  return <JobEstimate printer={printer} link={link} />;
}

function JobEstimate({ printer, link }: { printer: Printer; link?: PrusaLink | undefined }) {
  const extra = link?.extra;
  if (extra?.remaining != null || extra?.estimatedEnd) {
    return <PrusaEstimate remaining={extra.remaining} estimatedEnd={extra.estimatedEnd} />;
  }
  const left = secondsLeft(printer);
  if (left == null && link && printer.job_state === "printing") {
    return <p className="job-detail">finish time not reported</p>;
  }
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
  name?: string | undefined;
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

function JobName({ name, state }: { name?: string | undefined; state: Reach }) {
  if (state === "offline")
    return name ? (
      <p className="job" title={name}>
        {name}
      </p>
    ) : null;
  if (state === "idle") return <p className="job-note">Ready to print</p>;
  if (!name) return null;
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

export { reachLabel } from "./job-state";
