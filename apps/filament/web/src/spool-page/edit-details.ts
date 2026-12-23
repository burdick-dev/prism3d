import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { keys, resource } from "../data/query";
import { editDetails, getSpoolValues, type SpoolValues } from "../data/spool-details";
import type { Spool } from "../data/spools";
import { changesOf, type Editing, type Field, resultField, SECTIONS, shownText, textOf } from "./details-form";
import { spoolDialog } from "./dialog";
import { answer, editorRead } from "./editor-read";
import { actions, loading, problem, taskProblem, valueFrom } from "./markup";
import { Task } from "./task";

class EditDetails extends LitElement {
  static override properties = { spool: { attribute: false }, onClose: { attribute: false } };
  declare spool: Spool;
  declare onClose: () => void;
  private readonly values = new ResourceController<SpoolValues>(this);
  private readonly task = new Task(this);
  private readonly typed: Record<string, string> = {};
  private readonly restored = new Set<string>();
  private everything = false;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("spool") || changes.get("spool")) return;
    const code = this.spool.code;
    this.values.use(
      runtimeFor(this.ownerDocument),
      resource(keys.spoolDetails(code), async (context) => answer(await getSpoolValues(code, context))),
    );
  }

  protected override render() {
    const { spool } = this;
    const { value, error } = editorRead(this.values.value);
    const filament = spool.filament;
    const detail = [
      filament ? `${filament.brand} ${filament.name}` : null,
      filament?.material,
      filament?.diameters.length ? `${filament.diameters.join(" / ")} mm` : null,
      spool.custom ? "custom spool" : "linked to the catalog",
    ]
      .filter(Boolean)
      .join(" · ");
    return spoolDialog({
      title: `Edit filament · ${spool.color?.name ?? "Unknown color"}`,
      detail,
      className: "edit-details",
      onClose: this.close,
      body: html`${error ? problem(value ? `${error} The shown values may be out of date.` : error) : nothing}
        ${
          value
            ? this.form(value)
            : html`${error ? nothing : loading()}
          <div class="spool-actions filament-spool-detail-actions"><button type="button"
            class="pill secondary filament-spool-detail-pill" @click=${this.close}>Cancel</button></div>`
        }`,
    });
  }

  private form(loaded: SpoolValues) {
    const { values, copy, custom } = loaded;
    const editing = { values, copy, typed: this.typed, restored: this.restored };
    const results = values.filament.datasheet.map(resultField);
    const shown = this.everything ? results : results.slice(0, 2);
    const input = (field: Field) => this.field(field, editing, !custom && loaded.yours.includes(field.key));
    return html`<form class="spool-form details-form filament-spool-detail-form" @submit=${(event: SubmitEvent) => this.save(event, editing, results)} novalidate>
      ${SECTIONS.map(
        (section) => html`<fieldset class="filament-spool-detail-details-section">
        <legend class="filament-spool-detail-strong">${section.title}</legend>
        <div class="details-grid filament-spool-detail-details-grid">${section.fields.map(input)}</div></fieldset>`,
      )}
      ${
        results.length
          ? html`<fieldset class="filament-spool-detail-details-section">
        <legend class="filament-spool-detail-strong">Data sheet values</legend>
        <div class="details-grid filament-spool-detail-details-grid">${shown.map(input)}</div>
        ${
          results.length > shown.length
            ? html`<button type="button" class="text-link details-more filament-spool-detail-text-link" @click=${this.showAll}>
          Show all ${results.length} ▸</button>`
            : nothing
        }
      </fieldset>`
          : nothing
      }
      <p class="spool-note filament-spool-detail-note">${
        custom
          ? "These values are this spool’s own."
          : "A value you change is yours on this spool and shows as yours. The others follow the catalog when it changes."
      }
        Print settings are changed on the spool page.</p>
      ${taskProblem(this.task)}${actions(this.close, "Save", "Saving…", this.task)}
    </form>`;
  }

  private field(field: Field, editing: Editing, yours: boolean) {
    const { key } = field;
    return html`<div class="details-field filament-spool-detail-details-field">
      <label class="filament-spool-detail-field"><span>${field.label}</span>
        <input class="filament-spool-detail-input" .value=${shownText(field, editing)} placeholder="—"
        @input=${(event: Event) => {
          this.typed[key] = valueFrom(event);
          this.requestUpdate();
        }}></label>
      ${
        yours && !this.restored.has(key)
          ? html`<p class="details-yours filament-spool-detail-note">Yours · catalog ${textOf(field, editing.copy) || "none"} ·
        <button type="button" class="text-link filament-spool-detail-text-link" @click=${() => this.restore(key)}>Use the catalog’s</button></p>`
          : nothing
      }
    </div>`;
  }

  private readonly showAll = () => {
    this.everything = true;
    this.requestUpdate();
  };

  private restore(key: string) {
    this.restored.add(key);
    delete this.typed[key];
    this.requestUpdate();
  }

  private save(event: SubmitEvent, editing: Editing, results: Field[]) {
    event.preventDefault();
    const checked = changesOf([...SECTIONS.flatMap((section) => section.fields), ...results], editing);
    if (!checked.ok) return this.task.fail(checked.error, "invalid_detail");
    if (Object.keys(checked.changes).length === 0) return this.close();
    void this.task.run(() => editDetails(this.spool.code, checked.changes), this.onClose);
  }

  private readonly close = () => {
    if (!this.task.busy) this.onClose();
  };
}

customElements.define("filament-detail-edit-filament", EditDetails);

export function editDetailsDialog(spool: Spool, onClose: () => void) {
  return html`<filament-detail-edit-filament .spool=${spool} .onClose=${onClose}></filament-detail-edit-filament>`;
}
