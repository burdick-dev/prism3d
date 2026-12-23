import { html, nothing } from "lit";
import type { InputPicker } from "../../intake/input-picker";
import { type ProjectHistory, revisionChoices } from "../../project-files/file-api";
import { type RevisionTarget, revisionLabel } from "./history";
import { banner } from "./ui";

export function inputsDraft(
  target: RevisionTarget,
  history: ProjectHistory | undefined,
  picker: InputPicker,
  busy: boolean,
  close: () => void,
) {
  const choices = history ? revisionChoices(history) : [];
  const revisionId = target.revision.id;
  const current = choices.find((choice) => choice.id === revisionId);
  const label = current?.label ?? revisionLabel(target);
  if (current?.derivation && !busy) {
    const inputs = current.derivation;
    const labels = new Map(choices.map(({ id, label }) => [id, label]));
    return {
      kind: "recorded" as const,
      content: html`
      ${banner("already_recorded", "Inputs already recorded. These are the saved inputs.")}
      <p>${label}</p><ul>${inputs.revision_ids.map((id) => html`<li>${labels.get(id) ?? id}</li>`)}</ul>
      ${inputs.tool ? html`<p>${inputs.tool}</p>` : nothing}${inputs.settings ? html`<p>${inputs.settings}</p>` : nothing}
      <button type="button" class="projects-project-detail-chip" @click=${close}>Close</button>`,
    };
  }
  const fields = picker.render(history, revisionId, { disabled: busy, required: true });
  return {
    kind: "review" as const,
    inputs: current ? picker.derivation : undefined,
    content: html`
    <p>Confirm the inputs for <strong>${label}</strong>. Inputs cannot be changed once recorded. The file and its revision history stay intact.</p>
    ${fields}${picker.problem ? banner(picker.problem.code, picker.problem.message) : nothing}`,
  };
}
