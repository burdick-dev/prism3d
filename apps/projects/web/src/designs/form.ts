import { html, nothing } from "lit";
import type { Bookmark } from "../screen/navigation";
import type { Editor } from "./editor";
import { rememberDraft } from "./editor";
import { type Design, type DesignDetails, type LibraryTarget, priorities, stages } from "./model";
import { type Actions, button, guidance, header, notice, panels } from "./view";

const modes = {
  idea: ["Start with an idea", "Capture an idea", "Save idea"],
  link: ["Save a link", "Keep a reference", "Save link"],
  edit: ["Edit personal details", "Private details", "Save changes"],
} as const;
type Mode = keyof typeof modes;

interface FormView {
  readonly mode: Mode;
  readonly editor: Editor;
  readonly actions: Actions;
  readonly item?: Design;
  readonly bookmark?: Bookmark | undefined;
}

export function designForm({ mode, editor, item, actions, bookmark }: FormView) {
  const [title, heading, save] = modes[mode];
  const detail = editor.draft ?? editor.original;
  const pinned = editor.pendingCreation;
  const conflict = editor.conflict(item);
  const cancel = () =>
    item ? actions.show({ kind: "detail", id: item.id }, "edit-design") : actions.show({ kind: "choose" }, mode);
  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (conflict || !(event.currentTarget instanceof HTMLFormElement)) return;
    actions.save(editor.submission(event.currentTarget, item), (id) => ({ kind: "detail", id }));
  }
  const form = html`<form class="projects-my-designs-form" aria-label=${title} @submit=${submit}
    @input=${(event: Event) => rememberDraft(event, editor)} @change=${(event: Event) => rememberDraft(event, editor)}>
    <h2 class="projects-my-designs-heading">${heading}</h2>
    ${fields(mode, detail, !!pinned, bookmark)}
    ${conflict ? reviewConflict(editor, item, actions.render) : nothing}
    <div class="projects-my-designs-actions">
      ${submitButton(pinned ? "Retry save" : save, conflict || editor.write.status === "saving")}
      ${button("Cancel", cancel, { tone: "secondary" })}
    </div>
  </form>`;
  return html`${header(title)}${panels(form, formGuidance(mode))}`;
}

function fields(mode: Mode, details: DesignDetails | undefined, disabled: boolean, bookmark?: Bookmark) {
  return html`<label class="projects-my-designs-field">Title
      <input class="projects-my-designs-control" name="title" maxlength="200" required pattern=".*\\S.*"
        .value=${details?.title ?? bookmark?.title.slice(0, 200) ?? ""} ?disabled=${disabled}>
    </label>
    ${
      mode === "idea"
        ? nothing
        : html`<label class="projects-my-designs-field">Address
      <input class="projects-my-designs-control" name="source_url" type="url" maxlength="4096"
        ?required=${mode === "link"} .value=${details?.source_url ?? bookmark?.url ?? ""} ?disabled=${disabled}>
    </label>`
    }
    ${note(details?.notes ?? "", disabled, 4)}
    ${mode === "edit" && details ? preferences(details) : nothing}`;
}

function note(value: string, disabled: boolean, rows: number) {
  return html`<label class="projects-my-designs-field">Private note
    <textarea class="projects-my-designs-control projects-my-designs-textarea" name="notes" maxlength="4000" rows=${rows}
      .value=${value} ?disabled=${disabled}></textarea>
  </label>`;
}

function preferences(details: DesignDetails) {
  return html`<label class="projects-my-designs-field">Stage
      <select class="projects-my-designs-control" name="stage" .value=${details.stage}>
        <option value="idea">${stages.idea}</option>
        <option value="design">${stages.design}</option>
        <option value="preparing">${stages.preparing}</option>
        <option value="testing">${stages.testing}</option>
        <option value="ready">${stages.ready}</option>
      </select>
    </label>
    <label class="projects-my-designs-field">Priority
      <select class="projects-my-designs-control" name="priority" .value=${details.priority}>
        <option value="low">${priorities.low}</option>
        <option value="normal">${priorities.normal}</option>
        <option value="high">${priorities.high}</option>
      </select>
    </label>
    <label class="projects-my-designs-field">Printer type
      <input class="projects-my-designs-control" name="printer_type" maxlength="120" placeholder="Any compatible printer"
        .value=${details.printer_type ?? ""}>
    </label>
    <label class="projects-my-designs-field">Material
      <input class="projects-my-designs-control" name="material" maxlength="120" placeholder="No material preference"
        .value=${details.material ?? ""}>
    </label>`;
}

function reviewConflict(editor: Editor, item: Design | undefined, render: Actions["render"]) {
  function keep() {
    editor.reviewed = item?.details;
    render();
  }
  return html`${notice("This design changed in another tab. Keep your edits to replace only the fields you changed, or cancel to see the latest version.", "edit-conflict")}
    ${button("Keep my edits", keep, { tone: "secondary" })}`;
}

const advice = {
  idea: ["No project needed", "This idea belongs to you, not a shared Library project."],
  link: [
    "No download",
    "Saving stores the address only. It doesn’t contact the site, fetch a preview or import a design.",
  ],
  edit: [
    "Only your list changes",
    "Preferences don’t assign a printer or reserve material. Changing priority doesn’t move this design.",
  ],
} as const;

function formGuidance(mode: Mode) {
  const [title, text] = advice[mode];
  return guidance(title, text);
}

function submitButton(label: string, disabled: boolean) {
  return html`<button class="projects-my-designs-button" type="submit" ?disabled=${disabled}>${label}</button>`;
}

export function createReference(editor: Editor, actions: Actions, target: LibraryTarget, reset: () => void) {
  const pinned = editor.pendingCreation;
  const detail = pinned?.details ?? editor.draft;
  const hint = actions.id("experiment-name");
  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    actions.save(editor.submission(event.currentTarget, undefined, target), (id) => ({ kind: "linked", id }));
  }
  return html`<form class="projects-my-designs-form projects-my-designs-link-form" aria-label="New personal design" @submit=${submit}
    @input=${(event: Event) => rememberDraft(event, editor)}>
    <label class="projects-my-designs-field">Design title
      <input class="projects-my-designs-control" name="title" maxlength="200" required pattern=".*\\S.*"
        .value=${detail?.title ?? ""} aria-describedby=${hint} ?disabled=${!!pinned}>
    </label>
    <span class="projects-my-designs-hint" id=${hint}>Give this experiment a private name.</span>
    ${note(detail?.notes ?? "", !!pinned, 3)}
    <div class="projects-my-designs-actions">
      ${submitButton(pinned ? "Retry save" : "Add to My Designs", editor.write.status === "saving")}
      ${button("Change", reset, { tone: "secondary", disabled: !!pinned })}
    </div>
  </form>`;
}
