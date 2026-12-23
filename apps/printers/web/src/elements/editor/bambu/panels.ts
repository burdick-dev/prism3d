import { html, nothing, type TemplateResult } from "lit";
import type { BambuControls, DeveloperMode } from "../../../fleet-data/printers";
import { button, checked, heading } from "../view";
import type { BambuSetup } from "./state";

const manualAction = "I checked Developer Mode";
const monitoring = "Continue monitoring only";
const verified = { title: "Developer Mode is on", detail: "Prism3D can monitor and control this printer." };
const off = "Developer Mode is off";

type Result = {
  title: string;
  detail: string;
  callout?: string;
  followUp?: { action: "retry" | "manual"; label: string };
  choice: { controls: BambuControls; add: string; edit: string };
};

const results: Record<DeveloperMode, Result> = {
  on: { ...verified, choice: { controls: "verified", add: "Save printer", edit: "Use verified controls" } },
  off: {
    title: off,
    detail: "Prism3D can monitor this printer, but the printer will not accept controls.",
    callout:
      "To use controls, turn on LAN Only and Developer Mode on the printer, then check again. Prism3D never changes these settings.",
    followUp: { action: "retry", label: "Check again" },
    choice: { controls: "monitoring_only", add: monitoring, edit: monitoring },
  },
  unverified: {
    title: "Monitoring works",
    detail:
      "This printer did not report whether Developer Mode is on, so Prism3D cannot verify that it will accept controls.",
    callout: "It will be saved for monitoring only unless you confirm Developer Mode yourself.",
    followUp: { action: "manual", label: manualAction },
    choice: { controls: "monitoring_only", add: "Save for monitoring only", edit: monitoring },
  },
};

function panel(title: string, detail: string, content: TemplateResult, focusHeading = true) {
  return html`${heading("Printers", "A live view of the machines in your workshop.")}
    <section class="printers-editor-panel">
      <h2 class="printers-editor-panel-title" tabindex="-1" data-pe-focus=${focusHeading ? title : nothing}>${title}</h2>
      <p class="printers-editor-hint">${detail}</p>${content}
    </section>`;
}

export function checkPanels(
  state: BambuSetup,
  options: { editing: boolean; busy: boolean; cancel(): void; choose(controls: BambuControls): void },
) {
  const { editing, busy, cancel, choose } = options;
  const { step, manual } = state;
  if (step.kind === "checking")
    return panel(
      "Checking the printer…",
      "Prism3D reads status only and does not send a test command.",
      html`
      <div class="printers-editor-actions">${button("Cancel", cancel)}</div>
    `,
    );
  if (manual) return manualPanel(state, options, manual === "checked");
  if (step.kind !== "result") return nothing;
  const { title, detail, callout, followUp, choice } = results[step.mode];
  const actions = { retry: () => void state.check(step.draft), manual: () => state.confirm("unchecked") };
  return panel(
    title,
    detail,
    html`
    ${callout ? html`<p class=${step.mode === "off" ? "printers-editor-callout pe-off" : "printers-editor-callout"}>${callout}</p>` : nothing}
    <div class="printers-editor-actions">
      ${button("Cancel", cancel, busy)}
      ${followUp ? button(followUp.label, actions[followUp.action], busy) : nothing}
      ${button(busy ? "Saving…" : editing ? choice.edit : choice.add, () => choose(choice.controls), busy, "primary")}
    </div>
  `,
  );
}

function manualPanel(
  state: BambuSetup,
  { editing, busy, choose }: { editing: boolean; busy: boolean; choose(controls: BambuControls): void },
  confirmed: boolean,
) {
  return panel(
    "Allow controls?",
    "Prism3D could not verify Developer Mode on this printer. Controls are sent only when you use them.",
    html`<p class="printers-editor-callout">Prism3D does not change these settings and does not send a test command.
      If Developer Mode is off, controls will fail.</p>
      <label class="printers-editor-check-label">
        <input class="printers-editor-check" type="checkbox" data-pe-focus="bambu-consent" .checked=${confirmed} ?disabled=${busy}
          @change=${(event: Event) => state.confirm(checked(event) ? "checked" : "unchecked")}>
        I checked on the printer itself that LAN Only and Developer Mode are both on.
      </label>
      <div class="printers-editor-actions">
        ${button("Back", () => state.confirm(undefined), busy)}
        ${button(busy ? "Saving…" : editing ? "Allow controls" : "Save and allow controls", () => choose("manual"), !confirmed || busy, "primary")}
      </div>`,
    false,
  );
}

const controlsViews = {
  on: verified,
  off: {
    title: `Monitoring only · ${off}`,
    detail: "Turn on LAN Only and Developer Mode on the printer, then recheck. Prism3D never changes these settings.",
  },
  manual: {
    title: "Controls enabled manually · Not verified by Prism3D",
    detail:
      "You confirmed LAN Only and Developer Mode on the printer. This applies to this connection and ends if the address, serial number or access code changes, or if a recheck finds Developer Mode off.",
  },
  unverified: {
    title: "Monitoring only · Developer Mode not verified",
    detail: "This printer does not report Developer Mode. Recheck, or confirm it yourself to allow controls.",
  },
  unchecked: {
    title: "Controls not checked for this connection",
    detail: "Recheck controls to find out whether Prism3D can verify Developer Mode.",
  },
};

export function editControls(state: BambuSetup, busy: boolean, check: (event: MouseEvent) => void) {
  const mode = state.observed;
  const status = mode === "unverified" && state.status === "manual" ? "manual" : (mode ?? "unchecked");
  const { title, detail } = controlsViews[status];
  return html`<section class="printers-editor-edit-controls" aria-label="Controls" data-control-state=${status}>
    <h3 class="printers-editor-control-title">Controls</h3>
    <strong>${title}</strong><p class="printers-editor-hint">${detail}</p>
    ${state.staged ? html`<p class="printers-editor-hint">Save changes to apply this choice.</p>` : nothing}
    <div class="printers-editor-actions">
      ${button("Recheck controls", check, busy)}
      ${status === "manual" ? button("Return to monitoring only", () => state.choose("monitoring_only"), busy) : nothing}
      ${status === "unverified" ? button(manualAction, () => state.confirm("unchecked"), busy) : nothing}
    </div>
  </section>`;
}
