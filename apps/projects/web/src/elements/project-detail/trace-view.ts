import { html, nothing } from "lit";
import type { ProjectHistory } from "../../project-files/file-api";
import { type Input, type Step, traceRevision } from "../../project-files/trace";
import { banner } from "./ui";

type Follow = (id: string) => void;

export function traceView(
  history: ProjectHistory | undefined,
  selected: string,
  start: string,
  follow: Follow,
  openHistory: () => void,
) {
  if (!history) return nothing;
  const trace = traceRevision(history, selected);
  if (!trace) return banner("revision_unavailable", "This revision is unavailable.");
  const { current, editParent, inputs, outputs } = trace;
  const settings = current.derivation?.settings;
  return html`
    <div class="projects-project-detail-trace-selection">
      <h3 class="projects-project-detail-subtitle" data-trace-selection tabindex="-1">${current.label}</h3>
      ${tool(current)}
      ${settings ? html`<span>Settings: <span class="trace-settings">${settings}</span></span>` : nothing}
      ${editParent ? html`<p>Edit parent: ${editParent}</p>` : nothing}
      <div class="projects-project-detail-chips">
        <button type="button" class="projects-project-detail-action" @click=${openHistory}>Open in history</button>
        ${selected !== start ? html`<button type="button" class="projects-project-detail-chip" @click=${() => follow(start)}>Back to start</button>` : nothing}
      </div>
    </div>
    ${steps("Input chain", "No recorded inputs.", inputs, follow)}
    ${steps("Direct outputs", "No recorded outputs.", outputs, follow)}`;
}

function tool(step: Step) {
  const value = step.derivation?.tool;
  return value ? html`<span>Tool: <span>${value}</span></span>` : nothing;
}

function steps(title: string, empty: string, entries: (Step | Input)[], follow: Follow) {
  const first = entries[0];
  return html`<div><div class="trace-heading">
    <h3 class="project-label">${title}</h3>${first && "distance" in first ? html`<span>Steps back from this revision</span>` : nothing}
  </div>${
    first
      ? html`<ol class="projects-project-detail-trace-steps" aria-label=${title}>${entries.map((entry) => step(entry, follow))}</ol>`
      : html`<p>${empty}</p>`
  }</div>`;
}

function step(entry: Step | Input, follow: Follow) {
  const input = "distance" in entry ? entry : undefined;
  return html`<li><button class="projects-project-detail-trace-step projects-project-detail-chip" type="button" ?disabled=${entry.unavailable} aria-label=${entry.unavailable ? entry.label : `Follow ${entry.label}`}
    @click=${() => follow(entry.id)}>
    <span class="trace-marker" aria-hidden="true">${input?.distance ?? "→"}</span>
    <span>${entry.label}<span class="projects-project-detail-trace-meta">
      ${input ? html`<span class="trace-distance">${input.distance === 1 ? "Direct input" : `${input.distance} steps back`}.</span>` : nothing}
      ${tool(entry)}${input ? html`<span>Used in ${input.usedIn.join("; ")}</span>` : nothing}
    </span></span>
    ${entry.unavailable ? nothing : html`<span class="trace-chevron" aria-hidden="true">›</span>`}
  </button></li>`;
}
