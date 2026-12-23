import { html, nothing } from "lit";
import { styleMap } from "lit/directives/style-map.js";
import { doneAt } from "../../fleet-data/card-text";
import { snapshotTimeLeft } from "../../fleet-data/fleet-printer";
import { formatLeft, type Printer } from "../../fleet-data/printers";
import type { JobDisplay } from "./job-display";
import "./preparation.css";

const unable = { label: "Unable to compare", warning: true };
const outcomes = {
  checking: { label: "Checking plate…", warning: false },
  change: { label: "Possible obstruction", warning: true },
  match: { label: "No obvious change", warning: false },
  lighting: unable,
  proportions: unable,
  alignment: unable,
  unavailable: unable,
} satisfies Record<NonNullable<Printer["preparation_result"]>, { label: string; warning: boolean }>;

export function preparationAdvisory(advisory: JobDisplay["advisory"]) {
  if (!advisory) return nothing;
  const result = advisory.result;
  const outcome = result && outcomes[result];
  return html`<div role="status" aria-label="Automatic plate check">
    ${
      outcome
        ? html`<p class="printers-job-advisory" data-result=${result} data-warning=${outcome.warning}>
      <strong class="printers-job-advisory-title">${outcome.label}</strong> · Keep clear while the printer is running. Inspect in person when safe.
    </p>`
        : nothing
    }
  </div>`;
}

export function stateLine({ state, label, indicator, since }: JobDisplay) {
  return html`<p class="job-state printers-job-state-line">
    <span class="printers-job-state" data-state=${state}>
      <i class="printers-job-state-dot" aria-hidden="true"></i>${label}
    </span>
    ${indicator ? html`<strong class="printers-job-indicator">${indicator}</strong>` : nothing}
    ${since ? html`<span class="printers-job-since">since ${since}</span>` : nothing}
  </p>`;
}

export function jobHeadline(headline: JobDisplay["headline"]) {
  if (!headline) return nothing;
  switch (headline.kind) {
    case "text":
      return headlineLine(headline.title, headline.time);
    case "estimate":
      return headlineLine(formatLeft(headline.left), doneAt(headline.left));
    case "cloud":
      return cloudEstimate(headline.left, headline.end);
    case "unknown-finish":
      return html`<p class="printers-job-detail">finish time not reported</p>`;
    default: {
      const unreachable: never = headline;
      return unreachable;
    }
  }
}

function headlineLine(title: string, time: string | undefined) {
  return html`<p class="printers-job-headline">
    <strong class="printers-job-headline-title">${title}</strong>
    ${time ? html`<span class="printers-job-detail">${time}</span>` : nothing}
  </p>`;
}

function cloudEstimate(left: number | null, end: string | null) {
  return html`<p class="prusa-estimate printers-job-headline printers-job-cloud-estimate">
    ${left != null ? html`<strong class="printers-job-headline-title">${snapshotTimeLeft(left)}</strong>` : nothing}
    ${
      end
        ? html`<span class="printers-job-detail">
      Est. finish <time datetime=${end}>${new Date(end).toLocaleString(undefined, {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
      })}</time>
    </span>`
        : nothing
    }
  </p>`;
}

export function jobLines({ state, name, detail }: JobDisplay) {
  return html`
    ${state === "idle" ? html`<p class="printers-job-detail">Ready to print</p>` : jobName(name)}
    ${detail ? html`<p class="printers-job-detail">${detail}</p>` : nothing}
  `;
}

function jobName(name: string | null) {
  return name ? html`<p class="printers-job-name" title=${name}>${name}</p>` : nothing;
}

export function progressBar(progress: number) {
  return html`<div class="printers-job-bar" role="progressbar" aria-label="Job progress"
    aria-valuenow=${progress} aria-valuemin="0" aria-valuemax="100">
    <span class="printers-job-segment" style=${styleMap({ width: `${progress}%` })}></span>
  </div>`;
}
