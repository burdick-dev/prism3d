import { html, nothing, type TemplateResult } from "lit";
import type { OverlayPrinter } from "../../settings/overlay-api";
import { fieldLabels, type OverlayOptions } from "../../settings/overlay-options";

const ended = new Map([
  ["complete", "Finished"],
  ["cancelled", "Stopped"],
  ["error", "Failed"],
]);

function reach(printer: OverlayPrinter) {
  if (printer.status === "unavailable") return "Offline";
  if (printer.job_state === "printing") return "Printing";
  if (printer.job_state === "paused") return "Paused";
  return printer.plate_cleared ? "Idle" : (ended.get(printer.job_state ?? "") ?? "Idle");
}

function secondsLeft(printer: OverlayPrinter, running: boolean) {
  if (!running) return;
  const { remaining_seconds, job_progress, print_duration } = printer;
  if (remaining_seconds != null) return Math.round(remaining_seconds);
  if (job_progress == null || print_duration == null || job_progress < 0.01 || job_progress >= 1 || print_duration <= 0)
    return;
  return Math.round((print_duration * (1 - job_progress)) / job_progress);
}

function timeLeft(seconds: number) {
  if (!seconds) return "0 min left";
  const minutes = Math.max(1, Math.round(seconds / 60));
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (!hours) return `${minutes} min left`;
  return rest ? `${hours} h ${rest} min left` : `${hours} h left`;
}

function temperatures(options: OverlayOptions, printer: OverlayPrinter) {
  const head = printer.toolheads?.find((item) => item.active || printer.toolheads?.length === 1);
  const heat = {
    nozzle: head?.temperature ?? printer.nozzle_temp,
    bed: printer.bed_temp,
    chamber: printer.chamber_temp,
  };
  return (["nozzle", "bed", "chamber"] as const).flatMap((id) => {
    const value = heat[id];
    if (!options.fields.includes(id) || value == null) return [];
    return [
      html`<span class=${`printers-streaming-overlays-temperature ${pill(options)}`}>${fieldLabels[id]} ${Math.round(value)}°C</span>`,
    ];
  });
}

function pill(options: OverlayOptions) {
  return options.style === "minimal" ? "printers-streaming-overlays-pill" : "";
}

function headline(options: OverlayOptions, progress: number | undefined, left: number | undefined) {
  if (progress === undefined && left === undefined) return nothing;
  return html`<div class=${`overlay-headline printers-streaming-overlays-headline ${pill(options)}`}>
    ${progress != null ? html`<span class="overlay-percent printers-streaming-overlays-percent" data-style=${options.style}>${progress}%</span>` : nothing}
    ${left != null ? html`<span>${timeLeft(left)}</span>` : nothing}
  </div>`;
}

function jobProgress(options: OverlayOptions, printer: OverlayPrinter, state: string, preparing: boolean) {
  if (preparing) return { progress: undefined, left: undefined };
  const progress =
    options.fields.includes("progress") && printer.job_progress != null
      ? Math.round(100 * printer.job_progress)
      : undefined;
  const running = state === "Printing" || state === "Paused";
  const left = options.fields.includes("left") ? secondsLeft(printer, running) : undefined;
  return { progress, left };
}

function report(options: OverlayOptions, printer: OverlayPrinter, state: string, preparing: boolean) {
  if (state === "Idle") return;
  const layer = options.fields.includes("layers") ? printer.details?.layer : undefined;
  const file = options.fields.includes("file") ? printer.job_name?.split(/[/\\]/).pop()?.trim() : undefined;
  return { ...jobProgress(options, printer, state, preparing), layer, file };
}

function job(options: OverlayOptions, readings: NonNullable<ReturnType<typeof report>>, total?: number | null) {
  const { progress, left, layer, file } = readings;
  if (progress === undefined && left === undefined && layer == null && !file) return nothing;
  return html`<div class="overlay-job printers-streaming-overlays-job" data-style=${options.style}>
    ${headline(options, progress, left)}
    ${layer != null ? html`<span class=${pill(options)}>${total == null ? `Layer ${layer}` : `Layer ${layer} of ${total}`}</span>` : nothing}
    ${file ? html`<span class=${`overlay-file printers-streaming-overlays-ellipsis ${pill(options)}`} title=${file}>${file}</span>` : nothing}
  </div>`;
}

function readings(options: OverlayOptions, printer: OverlayPrinter, state: string, preparing: boolean) {
  if (state === "Offline") return nothing;
  const reports = report(options, printer, state, preparing);
  const heat = temperatures(options, printer);
  const details = reports ? job(options, reports, printer.details?.total_layers) : nothing;
  if (details === nothing && !heat.length) return nothing;
  const progress = reports?.progress;
  return html`<div class="overlay-strip printers-streaming-overlays-strip" data-style=${options.style} data-layout=${options.layout}>
    ${details}
    ${
      heat.length
        ? html`<div class="overlay-temperatures printers-streaming-overlays-temperatures"
      data-style=${options.style} data-layout=${options.layout}>${heat}</div>`
        : nothing
    }
    ${
      progress != null
        ? html`<div class="overlay-progress printers-streaming-overlays-progress" role="progressbar"
      aria-label="Job progress" aria-valuenow=${progress} aria-valuemin="0" aria-valuemax="100">
      <span class="printers-streaming-overlays-meter" style=${`width:${progress}%`}></span>
    </div>`
        : nothing
    }
  </div>`;
}

const mark = html`<svg class="printers-streaming-overlays-mark" viewBox="0 0 48 49" fill="none" aria-hidden="true" focusable="false">
  <path d="M24 20.01 25.913 23.427h-3.826Z" style="fill:var(--spectrum-red)"></path>
  <path d="M21.359 24.727h5.282l1.914 3.416h-9.11Z" style="fill:var(--spectrum-orange)"></path>
  <path d="M18.717 29.443h10.566l1.913 3.417H16.804Z" style="fill:var(--spectrum-yellow)"></path>
  <path d="M16.076 34.16h15.848l1.913 3.417H14.163Z" style="fill:var(--spectrum-green)"></path>
  <path d="M13.435 38.877h21.13l1.914 3.416H11.521Z" style="fill:var(--spectrum-blue)"></path>
  <path d="M10.793 43.593h26.414l1.913 3.417H8.88Z" style="fill:var(--spectrum-violet)"></path>
  <path d="M15.6 7.56H24v9.45ZM24 7.56h8.4L24 17.01Z" fill="currentColor"></path>
  <rect x="18.225" width="11.55" height="6.3" rx="1.68" fill="currentColor"></rect>
</svg>`;

function identity(name: string, model: string, status: string) {
  const printer = name || model;
  if (!printer && !status) return nothing;
  return html`<div class="overlay-identity printers-streaming-overlays-identity">
    ${printer ? printerIdentity(name, model) : nothing}
    ${
      status
        ? html`<span class="overlay-status printers-streaming-overlays-status printers-streaming-overlays-ellipsis"
      ?data-with-printer=${!!printer} title=${status}>${status}</span>`
        : nothing
    }
  </div>`;
}

function printerIdentity(name: string, model: string) {
  return html`<div class="overlay-printer printers-streaming-overlays-printer">
    ${name ? html`<span class="printers-streaming-overlays-ellipsis" title=${name}>${name}</span>` : nothing}
    ${model ? html`<span class="printers-streaming-overlays-ellipsis printers-streaming-overlays-model" title=${model}>${model}</span>` : nothing}
  </div>`;
}

export function graphics(printer: OverlayPrinter, options: OverlayOptions, media: TemplateResult | typeof nothing) {
  const state = reach(printer);
  const preparing = state === "Printing" && !!printer.details?.preparing;
  const status = options.fields.includes("status") ? (preparing ? "Preparing" : state) : "";
  const name = options.fields.includes("name") ? printer.name.trim() : "";
  const model = options.fields.includes("model") ? printer.model.name.trim() : "";
  const color = (hex: string, fallback: string) => (/^#[\da-f]{6}$/i.test(hex) ? hex : fallback);
  const artwork = `--overlay-from:${color(options.from, "#63e6ce")};--overlay-to:${color(options.to, "#5598ff")};--overlay-opacity:${options.opacity}%`;
  return html`<div class="overlay-graphics printers-streaming-overlays-graphics" data-layout=${options.layout}>
    ${media}
    <div class="overlay-art printers-streaming-overlays-art" data-style=${options.style} data-size=${options.size} style=${artwork}>
      <div class="overlay-header printers-streaming-overlays-header">
        ${identity(name, model, status)}
        ${options.logo ? html`<div class="overlay-logo printers-streaming-overlays-logo">${mark} Prism3D</div>` : nothing}
      </div>
      ${readings(options, printer, state, preparing)}
    </div>
  </div>`;
}
