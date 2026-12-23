import { html, nothing } from "lit";
import { clockAt } from "../../fleet-data/card-text";
import { type PersonalPrinter, snapshotTimeLeft } from "../../fleet-data/fleet-printer";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { enclosureReadings, toolheadReadings } from "../../fleet-data/readings";
import { type ConnectionPill, connectionDetails } from "./connection-pill";
import { glyph } from "./facts";

function syncLabel(link: PrusaLink) {
  const checked = link.cloud.snapshot.checked_at;
  if (!checked) return "PrusaLink · Prusa Connect not synced yet";
  const paired = link.local.status === "connected";
  const label = paired ? "PrusaLink + Prusa Connect" : "Prusa Connect only";
  return html`${link.fresh ? `${label} · synced` : "PrusaLink · Prusa Connect last synced"}
    <time datetime=${checked} title=${new Date(checked).toLocaleString()}>${clockAt(Date.parse(checked) / 1000)}</time>`;
}

function localFields({ local, extra }: PrusaLink) {
  if (local.status !== "connected") return "Not answering";
  const fields = ["Printer status"];
  if (local.job_state === "printing" || local.job_state === "paused") {
    if (local.job_progress != null) fields.push("Progress");
    if (local.remaining_seconds != null) fields.push("Time left");
  }
  fields.push(...heaterFields({ local, extra }));
  if (local.toolheads.some((tool) => tool.nozzle?.diameter != null)) fields.push("Nozzle diameter");
  return fields.join(" · ");
}

function heaterFields({ local, extra }: Pick<PrusaLink, "local" | "extra">) {
  const fields: string[] = [];
  for (const reading of [...toolheadReadings(local), ...enclosureReadings(local)]) {
    fields.push(`${reading.label} temperature`);
    if (reading.target != null) fields.push(`${reading.label} target`);
  }
  for (const reading of extra?.missing ?? []) {
    if (reading.target != null && !extra?.targets.has(reading.label)) fields.push(`${reading.label} target`);
  }
  return fields;
}

function cloudFields({ local, extra, fresh }: PrusaLink) {
  if (local.status !== "connected" && fresh) return "All current readings · Monitoring only";
  if (extra) return [...extra.fields, ...extra.hardware].join(" · ");
  return fresh ? "No additional readings" : "No current readings";
}

export function prusaSources(link: PrusaLink | undefined, pill: ConnectionPill) {
  if (!link) return nothing;
  const fallback = link.local.status !== "connected" && link.fresh;
  return html`<div class="printers-card-prusa-route">
    ${pill.render({
      key: link.cloud.id,
      state: fallback ? "fallback" : link.fresh ? "fresh" : "stale",
      title: "Reading sources",
      label: html`${glyph("cloud")} <span>${syncLabel(link)}</span>`,
      body: connectionDetails([
        ["PrusaLink", localFields(link)],
        ["Prusa Connect", cloudFields(link)],
      ]),
    })}
    ${fallback ? html`<p class="job-detail">PrusaLink isn't answering on your network. These readings come from Prusa Connect, and controls are off until the local connection is back.</p>` : nothing}
    ${link.extra?.hardware.length ? html`<p class="job-detail">${link.extra.hardware.join(" · ")}</p>` : nothing}
  </div>`;
}

function estimate(remaining: number | null, estimatedEnd: string | null) {
  if (remaining === null && !estimatedEnd) return nothing;
  return html`<p class="job-left prusa-estimate">
    ${remaining === null ? nothing : html`<strong>${snapshotTimeLeft(remaining)}</strong>`}
    ${
      estimatedEnd
        ? html`<span>Est. finish <time datetime=${estimatedEnd}>${new Date(estimatedEnd).toLocaleString(undefined, {
            month: "short",
            day: "numeric",
            hour: "numeric",
            minute: "2-digit",
          })}</time></span>`
        : nothing
    }
  </p>`;
}

export function cloudJob(printer: PersonalPrinter, link: PrusaLink | undefined) {
  const { reading, progress, remaining, estimatedEnd } = printer;
  return html`<section class="job-block printers-card-cloud-job" aria-label="Job">
    <p class="job-state" aria-live="polite">
      <span class="state ${reading.tone}"><i aria-hidden="true"></i>${reading.label}</span>
      ${link ? nothing : html`<span class="printers-card-prusa-source">${glyph("cloud")}Prusa Connect</span>`}
      ${progress === null ? nothing : html`<strong>${progress}%</strong>`}
    </p>
    ${estimate(remaining, estimatedEnd)}
    ${
      progress === null
        ? nothing
        : html`<div class="printers-card-cloud-bar" role="progressbar" aria-label="Job progress"
      aria-valuenow=${progress} aria-valuemin="0" aria-valuemax="100"><span class="printers-card-cloud-fill" style=${`width:${progress}%`}></span></div>`
    }
    ${
      link && !link.fresh && link.lastCloud != null
        ? html`<p class="job-detail">Trying to reconnect · last seen ${clockAt(link.lastCloud)}</p>`
        : nothing
    }
  </section>`;
}
