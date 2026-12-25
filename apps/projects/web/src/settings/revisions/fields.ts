import { html, nothing } from "lit";
import { settingHelp } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import { options, picker } from "./controls";
import { captures, displays, isChoice, limits, type Policy, retentions, validNumber } from "./policy";

function timing({ capture, presentation }: Policy) {
  const uses = [];
  if (capture === "session") uses.push("quiet period after the last edit");
  if (capture === "scheduled") uses.push("interval since the last revision");
  if (presentation === "sessions") uses.push("gap between history sessions");
  return uses.join(" and ");
}

function needsAmount(retention: Policy["retention"]) {
  return retention === "days" || retention === "last";
}

// Both numbers are required on the wire, even after hiding an unfinished field.
function update(policy: Policy, change: Partial<Policy>): Policy {
  const next = { ...policy, ...change };
  return {
    ...next,
    minutes: timing(next) || validNumber("minutes", next.minutes) ? next.minutes : 30,
    amount: needsAmount(next.retention) || validNumber("amount", next.amount) ? next.amount : 10,
  };
}

function numberField(
  field: keyof typeof limits,
  value: number,
  hint: string,
  panelId: string,
  edit: (update: Partial<Policy>) => void,
) {
  const hintId = `${panelId}-${field}`;
  return html`<div class="projects-settings-revision-number">
    <label class="projects-settings-revision-label">
      ${field === "minutes" ? "Minutes" : "Amount"}
      <input class="projects-settings-revision-input projects-settings-revision-spinbutton" type="number" min="1" max=${limits[field]}
        step="1" required aria-invalid=${!validNumber(field, value)} aria-describedby=${hintId}
        .value=${Number.isNaN(value) ? "" : String(value)} @input=${(event: Event) => {
          if (event.currentTarget instanceof HTMLInputElement) edit({ [field]: event.currentTarget.valueAsNumber });
        }} />
    </label>
    <span class="projects-settings-revision-hint" id=${hintId}>${hint}</span>
  </div>`;
}

export function fields(policy: Policy, panelId: string, disabled: boolean, edit: (next: Policy) => void) {
  const { capture, retention, presentation, minutes, amount } = policy;
  const time = timing(policy);
  const change = (partial: Partial<Policy>) => edit(update(policy, partial));
  return html`
    <fieldset class="projects-settings-revision-fields" ?disabled=${disabled}>
      ${picker("Capture", options(captures), capture, disabled, (value) => {
        if (isChoice(captures, value)) change({ capture: value });
      })}
      ${picker("History display", options(displays), presentation, disabled, (value) => {
        if (isChoice(displays, value)) change({ presentation: value });
      })}
      ${time ? numberField("minutes", minutes, `Sets the ${time}.`, panelId, change) : nothing}
    </fieldset>
    <p class="projects-settings-revision-note">
      With automatic capture, Projects scans every minute while a writer has a project in view. Only settled edits to
      tracked files can be saved. Edits overwritten between scans can’t be recovered. Grouped history starts a new
      session after a branch or an idle gap.
    </p>
    <fieldset class="projects-settings-revision-fields" ?disabled=${disabled}>
      ${picker("Retention", options(retentions), retention, disabled, (value) => {
        if (isChoice(retentions, value)) change({ retention: value });
      })}
      ${
        needsAmount(retention)
          ? numberField(
              "amount",
              amount,
              retention === "days" ? "Number of days." : "Number of revisions.",
              panelId,
              change,
            )
          : nothing
      }
    </fieldset>
    <p class="projects-settings-revision-note">
      ${
        retention === "progressive"
          ? "Keep all revisions for 24 hours, then the last per UTC day for 30 days, then the last per UTC month. "
          : nothing
      }Retention is a preview only. Nothing is deleted. Pin a revision to protect it.
      ${settingHelp("Protected history", "The retention preview keeps originals, pinned revisions and the files they depend on. It never deletes a revision.", settingsHelp["protected-history"])}
    </p>
  `;
}
