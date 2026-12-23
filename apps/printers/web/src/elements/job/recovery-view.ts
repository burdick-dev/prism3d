import { html, nothing, type TemplateResult } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { type Ref, ref } from "lit/directives/ref.js";
import { levelLabel } from "../../fleet-data/errors";
import type { Fault } from "./job-display";
import type { RecoveryController } from "./recovery-controller";
import { canCheck, type RecoveryAction, type RecoveryOffer, type RecoveryView } from "./recovery-data";

const copy: Record<RecoveryAction, { label: string; confirm: string }> = {
  refill_resume: {
    label: "Filament replaced — resume",
    confirm: "Load matching filament before confirming. This asks the printer to resume the print.",
  },
  fixed_resume: {
    label: "Problem fixed — resume",
    confirm: "Fix the reported problem before confirming. This asks the printer to resume the print.",
  },
  extruded_continue: {
    label: "Filament extruded — continue",
    confirm: "Confirm that filament came out of the nozzle. This asks the printer to continue the print.",
  },
  retry_feeding: {
    label: "Retry feeding",
    confirm: "This retries feeding. It doesn’t request print resume.",
  },
  retry_fixed: {
    label: "Retry after fixing",
    confirm: "Fix the reported problem before confirming. This asks the printer to retry the operation.",
  },
  continue_feeding: {
    label: "Filament rechecked — continue feeding",
    confirm: "Check the filament path before confirming. This continues the feeding step, not the print itself.",
  },
};

export type Selection = { offer: string; action: RecoveryAction; opener: HTMLButtonElement };
type ChoiceEvents = {
  choose: (selection: Selection) => void;
  cancel: () => void;
  confirm: (offer: string, action: RecoveryAction) => void;
  check: () => void;
};
type Confirmation = { warningId: string; legend: Ref<HTMLLegendElement> };

export function jobFault(
  fault: Fault | null,
  announcement: string | null,
  code: string | undefined,
  recovery: RecoveryController,
  selected: Selection | null,
  confirmation: Confirmation,
  events: ChoiceEvents,
) {
  const { view, unread, checking } = recovery;
  const message = recoveryMessage(view);
  const status = message ? recoveryStatus(view, message, unread, checking, events.check) : nothing;
  const inline = fault && "code" in view && view.code === code;
  const content = view.state === "offered" && !unread ? recoveryChoice(view, selected, confirmation, events) : status;
  return html`
    ${fault ? errorPanel(fault, inline ? content : nothing) : nothing}
    ${inline ? nothing : status}
    <p class="printers-job-announcement" role="status" data-state=${message ? view.state : nothing}
      data-unread=${message && unread ? "true" : nothing}>${message ? statusAnnouncement(message, unread, checking) : announcement}</p>
  `;
}

function errorPanel(fault: Fault, content: TemplateResult | ReturnType<typeof recoveryChoice> | typeof nothing) {
  return html`<section class="printers-job-error" data-level=${fault.level} aria-label=${fault.title}>
    <p class="printers-job-error-title">
      <i class="printers-job-error-dot" aria-hidden="true"></i>
      <strong class="printers-job-error-name">${fault.title}</strong>
      <span class="printers-job-error-level">${levelLabel[fault.level]}</span>
    </p>
    <p class="printers-job-error-detail">${fault.detail}</p>
    ${fault.said ? html`<p class="printers-job-error-code">${fault.said}</p>` : nothing}
    ${fault.code ? errorCode(fault.code, fault.link, fault.link_label) : nothing}
    ${content}
  </section>`;
}

function errorCode(code: string, link: string | undefined, label: string | undefined) {
  return html`<p class="printers-job-error-code">${
    link
      ? html`
    ${label ? html`<span>${code}</span> · ` : nothing}<a class="printers-job-error-link" href=${link} target="_blank" rel="noreferrer">
      ${label ?? code}<span aria-hidden="true"> ↗</span><span class="printers-job-announcement"> (opens the maker's page)</span>
    </a>`
      : code
  }</p>`;
}

function recoveryChoice(
  view: RecoveryOffer,
  selected: Selection | null,
  confirmation: Confirmation,
  events: ChoiceEvents,
) {
  const action = selected?.offer === view.offer ? selected.action : null;
  return keyed(
    view.offer,
    html`<div class="printers-job-recovery">
    ${action ? nothing : extrusionPrompt(view.actions)}
    <div class="printers-job-recovery-actions" ?hidden=${action !== null}>
      ${view.actions.map(
        (
          item,
          index,
        ) => html`<button type="button" class=${index === 0 ? "printers-job-button" : "printers-job-button secondary"}
        @click=${(event: Event) => {
          if (event.currentTarget instanceof HTMLButtonElement) {
            events.choose({ offer: view.offer, action: item, opener: event.currentTarget });
          }
        }}>${copy[item].label}</button>`,
      )}
    </div>
    ${action ? recoveryConfirmation(view.offer, action, confirmation, events) : nothing}
  </div>`,
  );
}

function extrusionPrompt(actions: readonly RecoveryAction[]) {
  if (!actions.includes("extruded_continue") || !actions.includes("retry_feeding")) return nothing;
  return html`<p class="printers-job-recovery-line"><strong>Did filament come out of the nozzle?</strong> If it did, continue. If nothing came out, retry feeding.</p>`;
}

function recoveryConfirmation(
  offer: string,
  action: RecoveryAction,
  { warningId, legend }: Confirmation,
  events: ChoiceEvents,
) {
  const { label, confirm } = copy[action];
  return html`<fieldset class="printers-job-confirm" aria-describedby=${warningId}
    @keydown=${(event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      events.cancel();
    }}>
    <legend ${ref(legend)} class="printers-job-confirm-title" tabindex="-1">Confirm: ${label}?</legend>
    <p id=${warningId} class="printers-job-recovery-line">${confirm} The printer can move and filament can come out of the nozzle. Keep hands clear.</p>
    <div class="printers-job-recovery-actions printers-job-confirm-actions">
      <button type="button" class="printers-job-button" aria-describedby=${warningId} @click=${() => events.confirm(offer, action)}>${label}</button>
      <button type="button" class="printers-job-button secondary" @click=${events.cancel}>Cancel</button>
    </div>
  </fieldset>`;
}

function recoveryMessage(view: RecoveryView) {
  switch (view.state) {
    case "sending":
      return `Sending ${copy[view.action].label.toLowerCase()}…`;
    case "pending":
      return "Request sent. Waiting for the printer to report what happened.";
    case "not_confirmed":
      return `${copy[view.action].label} not confirmed. The printer may already have acted. Check its screen before doing anything else.`;
    case "resumed":
      return "The printer confirmed the print resumed.";
    case "changed":
      return "The printer’s state changed. Check the current job and printer before doing anything else.";
    case "rejected":
      return "The printer rejected the recovery request. Check its guidance before doing anything else.";
    case "stale":
      return "The recovery option is no longer current. No request was sent to the printer.";
    case "offered":
    case "unavailable":
    case "ineligible":
      return null;
    default: {
      const unreachable: never = view;
      return unreachable;
    }
  }
}

function statusAnnouncement(message: string, unread: boolean, checking: boolean) {
  if (checking) return "Checking printer status…";
  return unread ? `Printer status could not be read. ${message}` : message;
}

function recoveryStatus(view: RecoveryView, message: string, unread: boolean, checking: boolean, check: () => void) {
  return html`<div class="printers-job-recovery">
    <p class="printers-job-recovery-line">${message}</p>
    ${unread ? html`<p class="printers-job-recovery-line">Printer status could not be read.</p>` : nothing}
    ${
      canCheck(view)
        ? html`<button type="button" class="printers-job-button" aria-disabled=${checking ? "true" : nothing} @click=${check}>
      ${checking ? "Checking printer…" : "Check printer now"}</button>`
        : nothing
    }
  </div>`;
}
