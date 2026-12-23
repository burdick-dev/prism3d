import { html, nothing } from "lit";
import { live } from "lit/directives/live.js";
import { type Derivation, type ProjectHistory, revisionChoices } from "../project-files/file-api";
import { field, intakeClass } from "./ui";

const maxInputs = 32;

function inputProblem(tool: string, settings: string) {
  if ([...tool].length > 120) return { code: "tool_too_long", message: "Use up to 120 characters for the tool." };
  if ([...settings].length > 1024)
    return { code: "settings_too_long", message: "Use up to 1024 characters for settings." };
  return undefined;
}

interface Options {
  readonly disabled?: boolean;
  readonly required?: boolean;
}

export class InputPicker {
  private selected: string[] = [];
  private tool = "";
  private settings = "";

  constructor(private readonly changed: () => void) {}

  get ids(): readonly string[] {
    return this.selected;
  }
  get problem() {
    return this.selected.length ? inputProblem(this.tool, this.settings) : undefined;
  }
  get derivation(): Derivation | undefined {
    if (!this.selected.length || this.problem) return undefined;
    return { revision_ids: this.selected, tool: this.tool || null, settings: this.settings || null };
  }

  reset() {
    this.selected = [];
    this.tool = "";
    this.settings = "";
  }

  render(history: ProjectHistory | undefined, parentId: string | undefined, { disabled, required }: Options = {}) {
    const revisions = history?.models ? revisionChoices(history) : [];
    const parent = revisions.find(({ id }) => id === parentId);
    const choices = revisions.filter(({ fileId }) => fileId !== parent?.fileId);
    if (!choices.length) return required ? html`<p>No other files are available as inputs.</p>` : nothing;
    return html`<fieldset class=${intakeClass("content")}>
      <legend>Input revisions${required ? "" : " (optional)"}</legend>
      <span class=${intakeClass("hint")}>Choose up to ${maxInputs} revisions used to make this file.</span>
      <div class=${intakeClass("input-revisions")}>
        ${choices.map(({ id, label }) => {
          const checked = this.selected.includes(id);
          return html`<label class=${intakeClass("check")}>
            <input type="checkbox" .checked=${live(checked)} ?disabled=${disabled || (!checked && this.selected.length >= maxInputs)}
              @change=${() => this.toggle(id)} />${label}
          </label>`;
        })}
      </div>
    </fieldset>
    ${this.selected.length ? this.processFields(disabled) : nothing}`;
  }

  private toggle(id: string) {
    if (this.selected.includes(id)) this.selected = this.selected.filter((value) => value !== id);
    else if (this.selected.length < maxInputs) this.selected = [...this.selected, id];
    this.changed();
  }

  private processFields(disabled = false) {
    return html`${field(
      "Tool",
      this.tool,
      (value) => {
        this.tool = value;
        this.changed();
      },
      {
        hint: "Optional. Up to 120 characters.",
        disabled,
      },
    )}
    <label class=${intakeClass("field")}>Settings
      <textarea class=${intakeClass("input")} rows="3" aria-label="Settings" .value=${live(this.settings)}
        ?disabled=${disabled} @input=${(event: Event) => {
          if (!(event.currentTarget instanceof HTMLTextAreaElement)) return;
          this.settings = event.currentTarget.value;
          this.changed();
        }}></textarea>
      <small class=${intakeClass("hint")}>Optional. Up to 1024 characters of plain text.</small>
    </label>`;
  }
}
