import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import {
  getMoving,
  leftAfter,
  type Moving,
  movingRows,
  needsReplacement,
  type Replacement,
  replacements,
} from "../data/deleting";
import { grams } from "../data/format";
import { keys, readValue, resource } from "../data/query";
import { deleteSpool, getUsedUp, type UsedUpSpool } from "../data/spool-changes";
import { nameOf } from "../data/spool-names";
import { getShelf, type Shelf, type Spool } from "../data/spools";
import { spoolDialog } from "./dialog";
import { loading, problem, taskProblem, valueFrom } from "./markup";
import { Task } from "./task";

class DeleteSpool extends LitElement {
  static override properties = {
    spool: { attribute: false },
    onDeleted: { attribute: false },
    onCancel: { attribute: false },
  };
  declare spool: Spool;
  declare onDeleted: () => void;
  declare onCancel: () => void;
  private readonly moving = new ResourceController<Moving>(this);
  private readonly shelf = new ResourceController<Shelf>(this);
  private readonly used = new ResourceController<UsedUpSpool[]>(this);
  private readonly task = new Task(this);
  private chosen = "";
  private take = true;
  private readingOptions = false;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    const runtime = runtimeFor(this.ownerDocument);
    if (changes.has("spool") && !changes.get("spool")) {
      const code = this.spool.code;
      this.moving.use(
        runtime,
        resource(keys.deleting(code), (context) => getMoving(code, context)),
      );
    }
    const moving = readValue(this.moving.value).value;
    if (!this.readingOptions && moving && needsReplacement(moving)) {
      this.readingOptions = true;
      this.shelf.use(runtime, resource(keys.shelf, getShelf));
      this.used.use(runtime, resource(keys.usedUp, getUsedUp));
    }
  }

  protected override render() {
    const { value, error } = readValue(this.moving.value);
    const title = `Delete spool ${nameOf(this.spool)}`;
    if (value && needsReplacement(value)) return this.replaceAndDelete(title, value, error);
    if (!value && !error)
      return spoolDialog({
        title,
        detail: "",
        className: "delete-spool",
        onClose: this.close,
        body: html`${loading()}${this.actions("Delete spool", true)}`,
      });
    return spoolDialog({
      title: `${title}?`,
      detail: "It is removed for good. If it was used, mark it used up instead.",
      className: "delete-plain",
      onClose: this.close,
      body: html`<form class="spool-form filament-spool-detail-form" @submit=${(event: SubmitEvent) => this.erase(event)}>
        ${taskProblem(this.task)}${this.actions("Delete spool")}
      </form>`,
    });
  }

  private replaceAndDelete(title: string, moving: Moving, stale: string | null) {
    const shelf = readValue(this.shelf.value);
    const used = readValue(this.used.value);
    const options = replacements(shelf.value, used.value, this.spool.code);
    const replacement = options.find((option) => option.code === this.chosen);
    const complete = Boolean(shelf.value && used.value);
    return spoolDialog({
      title,
      detail:
        "Prints and drying are recorded for this spool, so it is deleted only by moving them to another spool. No print is removed.",
      className: "delete-spool",
      onClose: this.close,
      body: html`<form class="spool-form filament-spool-detail-form" @submit=${(event: SubmitEvent) => this.erase(event, replacement ?? null)}>
        ${stale ? problem("The list of what moves may be out of date.") : nothing}
        <dl class="delete-spool-moves filament-spool-detail-rows" aria-label="What moves">
          ${movingRows(moving).map(
            ([what, how]) => html`<div class="filament-spool-detail-row">
            <dt class="filament-spool-detail-row-key">${what}</dt><dd class="filament-spool-detail-row-value">${how}</dd></div>`,
          )}
        </dl>
        <label class="delete-spool-field filament-spool-detail-field"><span>Move them to</span>
          <select class="filament-spool-detail-input" .value=${this.chosen} @change=${this.choose}>
            <option value="">Choose a spool</option>
            ${options.map((option) => html`<option value=${option.code}>${option.text}</option>`)}
          </select>
        </label>
        ${replacement && moving.grams > 0 ? this.takeUsage(replacement, moving.grams) : nothing}
        <p class="delete-spool-hint filament-spool-detail-note">Any spool you have can take them, in stock or used up, but not a removed one.
          Its history records what it took over.</p>
        ${shelf.error || used.error ? problem("The replacement list may be incomplete.") : nothing}
        ${taskProblem(this.task)}${this.actions("Delete and move", !complete && !replacement)}
      </form>`,
    });
  }

  private actions(label: string, disabled = false) {
    return html`<div class="spool-actions filament-spool-detail-actions">
      <button type="button" class="pill secondary filament-spool-detail-pill" autofocus ?disabled=${this.task.busy} @click=${this.close}>Cancel</button>
      <button type="submit" class="pill danger filament-spool-detail-pill" ?disabled=${this.task.busy || disabled}>${this.task.busy ? "Deleting…" : label}</button>
    </div>`;
  }

  private takeUsage(replacement: Replacement, moved: number) {
    const after = this.take
      ? `${replacement.code} would have ${grams(leftAfter(replacement, moved))} left.`
      : `${replacement.code} keeps ${grams(replacement.remaining)}.`;
    return html`<div class="delete-spool-take filament-spool-detail-delete-take">
      <label class="filament-spool-detail-link-option"><input type="checkbox" .checked=${this.take} @change=${this.toggle}>
        Take the ${grams(moved)} off ${replacement.code} too</label>
      <p class="filament-spool-detail-note">${after} Untick it when its weight already counts these prints, such as after weighing it.</p>
    </div>`;
  }

  private readonly choose = (event: Event) => {
    this.chosen = valueFrom(event);
    this.requestUpdate();
  };

  private readonly toggle = () => {
    this.take = !this.take;
    this.requestUpdate();
  };

  private erase(event: SubmitEvent, replacement?: Replacement | null) {
    event.preventDefault();
    if (replacement === null)
      return this.task.fail("Choose the spool its prints and drying runs move to.", "no_replacement");
    const target = replacement ? { code: replacement.code, takeUsage: this.take } : undefined;
    void this.task.run(() => deleteSpool(this.spool.code, target), this.onDeleted);
  }

  private readonly close = () => {
    if (!this.task.busy) this.onCancel();
  };
}

customElements.define("filament-detail-delete", DeleteSpool);

export function deleteDialog(spool: Spool, onDeleted: () => void, onCancel: () => void) {
  return html`<filament-detail-delete .spool=${spool} .onDeleted=${onDeleted} .onCancel=${onCancel}></filament-detail-delete>`;
}
