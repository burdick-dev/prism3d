import type { BrowserRuntime, ReadValue, Resource } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { InputPicker } from "../../intake/input-picker";
import type { ProjectHistory, ProjectModel } from "../../project-files/file-api";
import type { MetadataAction } from "../../project-files/metadata";
import type { Project } from "../../screen/library";
import { type Draft, draftTitle } from "./dialog-draft";
import { detailDialog, detailForm } from "./dialog-frame";
import { showRevision } from "./fragments";
import type { RevisionTarget } from "./history";
import { MoveForm } from "./move";
import { PreviewPane } from "./preview/pane";
import { inputsDraft } from "./record-inputs";
import { traceView } from "./trace-view";
import { banner, detailId, fieldValue, focusId, readData, readFeedback } from "./ui";

type Context = {
  project: Project;
  resource: Resource<Project>;
  runtime: BrowserRuntime;
  history: ReadValue<ProjectHistory> | undefined;
  retry: () => void;
  asset: (path: string) => string;
  cover: () => unknown;
  save: (action: MetadataAction) => Promise<string | undefined>;
};
export type DetailContext = Context;

export class DetailDialogs {
  private readonly id = detailId("modal");
  private readonly titleId = detailId("modal-title");
  private readonly moveForm: MoveForm;
  private readonly preview: PreviewPane;
  private readonly picker: InputPicker;
  private draft: Draft | undefined;
  private opener: HTMLElement | undefined;
  private busy = false;
  private error: string | undefined;
  private focusTrace = false;

  constructor(private readonly host: LitElement) {
    this.moveForm = new MoveForm(host);
    this.preview = new PreviewPane(host);
    this.picker = new InputPicker(() => this.host.requestUpdate());
  }

  reset() {
    this.close(false);
  }

  restrictWrites() {
    if (this.draft?.kind === "name" || this.draft?.kind === "inputs" || this.draft?.kind === "move") this.close(false);
  }

  name(event: Event, model?: ProjectModel) {
    this.open({ kind: "name", model, value: model?.name ?? "" }, event);
  }

  move(event: Event, runtime: BrowserRuntime) {
    this.open({ kind: "move" }, event);
    this.moveForm.open(runtime);
  }

  action(kind: "inputs" | "preview" | "trace", target: RevisionTarget, event: Event, context: Context) {
    if (kind === "trace") {
      this.open({ kind, target, selected: target.revision.id }, event);
      this.focusTrace = true;
    } else {
      this.open({ kind, target }, event);
      if (kind === "preview") this.preview.open(context.runtime, context.project, target.revision);
    }
  }

  private open(draft: Draft, event: Event) {
    if (this.draft) this.close(false);
    const opener = event.currentTarget;
    this.opener = opener instanceof HTMLElement ? opener : undefined;
    this.draft = draft;
    this.host.requestUpdate();
  }

  private close(restore = true) {
    if (!this.draft) return;
    const target = "target" in this.draft ? this.draft.target : undefined;
    this.draft = undefined;
    this.error = undefined;
    this.busy = false;
    this.focusTrace = false;
    this.dialog()?.close();
    this.preview.close();
    this.moveForm.close();
    this.picker.reset();
    if (restore) {
      if (canRestore(this.opener, target)) this.opener?.focus({ preventScroll: true });
      else if (target) focusId(this.host, `revision-${target.revision.id}`);
    }
    this.opener = undefined;
    this.host.requestUpdate();
  }

  private dialog() {
    return this.host.querySelector<HTMLDialogElement>(`#${this.id}`);
  }

  updated() {
    const dialog = this.dialog();
    if (!this.draft || !dialog) return;
    if (!dialog.open) {
      dialog.showModal();
      dialog.querySelector<HTMLElement>("h2")?.focus();
    }
    if (this.focusTrace) {
      const selection = dialog.querySelector<HTMLElement>("[data-trace-selection]");
      if (selection) {
        selection.focus();
        this.focusTrace = false;
      }
    }
    this.preview.updated();
  }

  render(context: Context) {
    const { draft } = this;
    if (!draft) return nothing;
    return detailDialog({
      id: this.id,
      titleId: this.titleId,
      title: draftTitle(draft),
      busy: this.busy || this.moveForm.busy,
      quickClose: draft.kind === "trace" || draft.kind === "preview",
      close: () => this.close(),
      body: this.body(draft, context),
    });
  }

  private body(draft: Draft, context: Context) {
    switch (draft.kind) {
      case "move":
        return this.moveForm.render(context.project, context.cover(), context.runtime, context.resource, () =>
          this.close(),
        );
      case "preview":
        return this.preview.render(context.project, draft.target.revision, context.asset);
      case "trace":
        return this.trace(draft, context);
      case "name":
        return this.nameForm(draft, context);
      case "inputs":
        return this.inputsForm(draft, context);
      default: {
        const exhaustive: never = draft;
        return exhaustive;
      }
    }
  }

  private trace(draft: Extract<Draft, { kind: "trace" }>, context: Context) {
    return html`
      ${readFeedback(
        context.history,
        context.retry,
        "Loading revision history…",
        "Could not load revision history.",
        "Could not refresh revision history. Links may be out of date.",
      )}
      ${traceView(
        readData(context.history),
        draft.selected,
        draft.target.revision.id,
        (id) => {
          draft.selected = id;
          this.focusTrace = true;
          this.host.requestUpdate();
        },
        () => {
          const selected = draft.selected;
          this.close();
          showRevision(this.host.ownerDocument, selected);
        },
      )}`;
  }

  private nameForm(draft: Extract<Draft, { kind: "name" }>, context: Context) {
    const trimmed = draft.value.trim();
    const long = [...trimmed].length > 80;
    const action: MetadataAction | undefined =
      trimmed && !long ? { kind: "name", modelId: draft.model?.id, name: trimmed } : undefined;
    return this.form(
      draft,
      context,
      draft.model ? "Save name" : "Create model",
      action,
      html`
      <label class="projects-project-detail-field">Model name
        <input class="projects-project-detail-input" required type="text" .value=${draft.value} ?disabled=${this.busy} aria-invalid=${long}
          @input=${(event: Event) => {
            draft.value = fieldValue(event);
            this.error = undefined;
            this.host.requestUpdate();
          }}>
      </label><span class="hint">Choose a unique name in this project, up to 80 characters.</span>`,
    );
  }

  private inputsForm(draft: Extract<Draft, { kind: "inputs" }>, context: Context) {
    const view = inputsDraft(draft.target, readData(context.history), this.picker, this.busy, () => this.close());
    if (view.kind === "recorded") return view.content;
    const action: MetadataAction | undefined = view.inputs
      ? { kind: "inputs", revisionId: draft.target.revision.id, inputs: view.inputs }
      : undefined;
    return this.form(draft, context, "Record inputs", action, view.content);
  }

  private form(draft: Draft, context: Context, label: string, action: MetadataAction | undefined, fields: unknown) {
    const code = draft.kind === "name" ? "save_failed" : "record_failed";
    return detailForm({
      label,
      submitting: draft.kind === "name" ? "Saving model…" : "Recording inputs…",
      error: this.error ? banner(code, this.error) : nothing,
      busy: this.busy,
      allowed: !!action,
      fields,
      submit: () => {
        if (action) void this.submit(draft, action, context);
      },
      cancel: () => this.close(),
    });
  }

  private async submit(draft: Draft, action: MetadataAction, context: Context) {
    if (this.busy || this.draft !== draft) return;
    this.busy = true;
    this.error = undefined;
    this.host.requestUpdate();
    const error = await context.save(action);
    if (this.draft !== draft) return;
    this.busy = false;
    if (error) this.error = error;
    else this.close();
    this.host.requestUpdate();
  }
}

function canRestore(opener: HTMLElement | undefined, target: RevisionTarget | undefined) {
  if (!opener?.isConnected || opener.matches(":disabled")) return false;
  return !target || opener.closest(".projects-project-detail-revision")?.id === `revision-${target.revision.id}`;
}
