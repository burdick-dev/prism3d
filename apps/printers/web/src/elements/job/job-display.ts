import { clockAt, duration, took } from "../../fleet-data/card-text";
import { noDetails, plateAndLayer } from "../../fleet-data/details";
import { errorDetail, levelLabel, type PrinterError, panelError, RAN_OUT } from "../../fleet-data/errors";
import { type Printer, progressPercent, type Reach, reach, secondsLeft } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { isPrintError } from "./recovery-data";

const labels: Record<Reach, string> = {
  printing: "Printing",
  paused: "Paused",
  finished: "Finished",
  stopped: "Stopped",
  failed: "Failed",
  offline: "Offline",
  idle: "Idle",
};

type Ended = "finished" | "stopped" | "failed";
const isEnded = (state: Reach): state is Ended => state === "finished" || state === "stopped" || state === "failed";
const running = (state: Reach) => state === "printing" || state === "paused";

type Headline =
  | { kind: "text"; title: string; time?: string | undefined }
  | { kind: "estimate"; left: number }
  | { kind: "cloud"; left: number | null; end: string | null }
  | { kind: "unknown-finish" };

export type Fault = {
  level: PrinterError["level"];
  title: string;
  detail: string;
  said: string | undefined;
  code: string | undefined;
  link: string | undefined;
  link_label: string | undefined;
};
export type RecoveryTarget = { id: Printer["id"]; job: number | string | null; code: string | undefined };

/** Select the values that affect this section's DOM or its commands, not the entire telemetry report. */
export function projectJob(
  printer: Printer,
  link: PrusaLink | undefined,
  printTotal: string | undefined,
  canOperate: boolean,
  isAdmin: boolean,
) {
  const state = reach(printer);
  const preparing = state === "printing" ? printer.details?.preparing || null : null;
  const progress = preparing ? null : (progressPercent(printer) ?? link?.extra?.progress ?? null);
  const error = panelError(printer, state);
  const passing = connectionNotice(printer, state) ?? doorOpened(printer, state);
  return {
    state,
    ...stateCaption(printer, state, preparing, progress),
    headline: headline(printer, state, preparing, error, link),
    detail: passing ?? jobDetail(printer, state, preparing),
    printTotal: printTotal || null,
    fault: error && displayFault(printer, error),
    announcement: error ? `${levelLabel[error.level]}: ${error.title}` : passing,
    ...jobImage(printer, state),
    ...commandTargets(printer, state, canOperate, error),
    advisory: isAdmin && preparing && printer.details?.layer === 0 ? { result: printer.preparation_result } : null,
  };
}

export type JobDisplay = ReturnType<typeof projectJob>;

function stateCaption(printer: Printer, state: Reach, preparing: string | null, progress: number | null) {
  const step = preparing ? printer.details?.preparing_step : null;
  const offlineAt = state === "offline" ? printer.offline_since : null;
  return {
    label: preparing ? "Preparing" : labels[state],
    indicator: step ? `Step ${step[0]} of ${step[1]}` : progress == null ? null : `${progress}%`,
    since: offlineAt == null ? null : clockAt(offlineAt),
    preparing: preparing !== null,
    progress,
  };
}

function jobImage(printer: Printer, state: Reach) {
  const name = state === "idle" ? null : printer.job_name?.trim() || null;
  return { name, plate: name && printer.plate_image ? { id: printer.id, image: printer.plate_image } : null };
}

function commandTargets(printer: Printer, state: Reach, canOperate: boolean, error: PrinterError | null) {
  const job = printer.job_started_at ?? printer.job_name;
  const id = printer.id;
  return {
    clear: canOperate && isEnded(state) ? { id, job, at: printer.job_ended_at ?? null } : null,
    recovery: canOperate && printer.model.protocol === "bambu" ? { id, job, code: pausedCode(state, error) } : null,
  };
}

function pausedCode(state: Reach, error: PrinterError | null) {
  return state === "paused" && isPrintError(error?.code) ? error.code : undefined;
}

function displayFault(printer: Printer, error: PrinterError): Fault {
  const { level, title, said, code, link, link_label } = error;
  return { level, title, detail: errorDetail(printer, error), said, code, link: makerLink(link), link_label };
}

function makerLink(link: string | undefined) {
  if (!link || !URL.canParse(link)) return undefined;
  const protocol = new URL(link).protocol;
  return protocol === "http:" || protocol === "https:" ? link : undefined;
}

function headline(
  printer: Printer,
  state: Reach,
  preparing: string | null,
  error: PrinterError | null,
  link: PrusaLink | undefined,
): Headline | null {
  if (preparing) return { kind: "text", title: preparing };
  if (isEnded(state)) return endedHeadline(printer, state);
  if (state === "offline") return offlineHeadline(printer);
  if (state === "paused") {
    if (error?.message === RAN_OUT) return { kind: "text", title: "Waiting for filament" };
    const paused = layerHeadline("Paused", printer.details?.layer, printer.paused_at);
    if (paused) return paused;
  }
  const extra = link?.extra;
  if (extra?.remaining != null || extra?.estimatedEnd) {
    return { kind: "cloud", left: extra.remaining ?? null, end: extra.estimatedEnd ?? null };
  }
  const left = secondsLeft(printer);
  if (left != null) return { kind: "estimate", left };
  return link && printer.job_state === "printing" ? { kind: "unknown-finish" } : null;
}

function endedHeadline(printer: Printer, state: Ended): Headline | null {
  const at = printer.job_ended_at;
  if (state !== "finished") {
    return layerHeadline(state === "stopped" ? "Stopped" : "Failed", printer.details?.layer, at);
  }
  if (at == null) return null;
  const elapsed = printer.print_duration;
  return { kind: "text", title: `Done at ${clockAt(at)}`, time: elapsed ? `took ${duration(elapsed)}` : undefined };
}

function layerHeadline(verb: string, layer: number | null | undefined, at: number | null | undefined): Headline | null {
  const time = at == null ? undefined : clockAt(at);
  if (layer != null && layer > 0) return { kind: "text", title: `${verb} at layer ${layer}`, time };
  return time === undefined ? null : { kind: "text", title: `${verb} at ${time}` };
}

function offlineHeadline(printer: Printer): Headline | null {
  const job = printer.job_state;
  if (job !== "printing" && job !== "paused") return null;
  const progress = printer.job_progress;
  return { kind: "text", title: progress == null ? `Was ${job}` : `Was ${job} · ${Math.round(progress * 100)}%` };
}

function connectionNotice(printer: Printer, state: Reach) {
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

function doorOpened(printer: Printer, state: Reach) {
  const at = printer.door_opened_at;
  return at != null && running(state) ? `Door opened ${clockAt(at)}` : null;
}

function jobDetail(printer: Printer, state: Reach, preparing: string | null) {
  if (preparing) {
    return printer.job_started_at == null ? null : `Started ${clockAt(printer.job_started_at)}`;
  }
  if (isEnded(state)) return endedDetail(printer, state);
  if (!running(state)) return null;
  return (state === "paused" ? heldLine(printer) : null) ?? plateAndLayer(printer.details ?? noDetails);
}

function endedDetail(printer: Printer, state: Ended) {
  const ran = printer.print_duration;
  if (!ran) return null;
  if (state === "stopped") return `Ran ${duration(ran)}`;
  return state === "finished" && printer.job_ended_at == null ? took(ran) : null;
}

/** A pause's held nozzle target, not its constantly changing temperature. */
function heldLine(printer: Printer) {
  const toolheads = printer.toolheads ?? [];
  const nozzle = toolheads.find((toolhead) => toolhead.active) ?? (toolheads.length === 1 ? toolheads[0] : undefined);
  const target = nozzle?.target;
  return target != null && target > 0 ? `Nozzle held at ${Math.round(target)}°` : null;
}
