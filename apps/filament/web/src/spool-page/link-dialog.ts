import { html, LitElement, nothing } from "lit";
import { colorText, type Keep, type LinkRow, linkSpools, type Suggestion } from "../data/linking";
import { spoolsTitle } from "../data/spool-names";
import type { Spool } from "../data/spools";
import { spoolDialog } from "./dialog";
import { labelOf, valueText } from "./link-values";
import { actions, spoolId, taskProblem } from "./markup";
import { Task } from "./task";

type LinkOptions = { suggestion: Suggestion; onLinked: (spools: Spool[]) => void; onClose: () => void; scope?: string };

class LinkDialog extends LitElement {
  static override properties = { options: { attribute: false } };
  declare options: LinkOptions;
  private readonly keeps: Keep[] = [];
  private readonly task = new Task(this);
  private readonly name = spoolId();

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { suggestion, scope = "filament-spool-detail" } = this.options;
    const title = spoolsTitle(suggestion.spools, suggestion.filament, suggestion.color.name);
    return spoolDialog({
      title: `Link ${title} to the catalog`,
      detail: `${colorText(suggestion)}, now in the catalog`,
      className: "link-dialog",
      scope,
      onClose: this.close,
      body: html`<form class="link-form ${scope}-link-form" @submit=${this.submit} novalidate>
        ${suggestion.rows.length ? this.choices(suggestion, scope) : nothing}
        <p class="spool-note ${scope}-note">Values that are the same, and values only the catalog has, come from the catalog.</p>
        ${taskProblem(this.task)}${actions(this.close, "Link", "Linking…", this.task, false, scope)}
      </form>`,
    });
  }

  private choices(suggestion: Suggestion, scope: string) {
    const several = suggestion.spools.length > 1;
    return html`
      <p class="spool-note ${scope}-note">These values differ. Choose which to keep for each.
        A value you keep from ${several ? "these spools" : "this spool"} is yours and stays when the catalog changes.</p>
      <div class="link-head ${scope}-link-head" aria-hidden="true">
        <span>Value</span><span>${several ? "These spools" : "This spool"}</span><span>Catalog</span>
      </div>
      ${suggestion.rows.map((row, at) => this.choice(row, at, several, scope))}`;
  }

  private choice(row: LinkRow, at: number, several: boolean, scope: string) {
    const label = labelOf(row.key);
    const theirs = valueText(row.key, row.spool) + (several ? ` on ${row.spools.join(", ")}` : "");
    const sides: readonly [Keep, string][] = [
      ["spool", theirs],
      ["catalog", valueText(row.key, row.catalog)],
    ];
    return html`<div class="link-row ${scope}-link-row" role="radiogroup" aria-label=${label}>
      <span class="link-label ${scope}-link-label">${label}</span>
      ${sides.map(
        ([side, text]) => html`<label class=${`${scope}-link-option`}>
        <input type="radio" class=${`${scope}-radio`} name=${`${this.name}-${at}`} .checked=${(this.keeps[at] ?? "catalog") === side}
          @change=${() => this.keep(at, side)}><span>${text}</span>
      </label>`,
      )}
    </div>`;
  }

  private keep(at: number, side: Keep) {
    this.keeps[at] = side;
    this.requestUpdate();
  }

  private readonly submit = (event: SubmitEvent) => {
    event.preventDefault();
    const options = this.options;
    const choices = options.suggestion.rows.map((_, at) => this.keeps[at] ?? "catalog");
    void this.task.run(
      () => linkSpools(options.suggestion, choices),
      (linked) => {
        options.onLinked(linked.spools);
        options.onClose();
      },
    );
  };

  private readonly close = () => {
    if (!this.task.busy) this.options.onClose();
  };
}

customElements.define("filament-link-spools-dialog", LinkDialog);

export function linkDialog(options: LinkOptions) {
  return html`<filament-link-spools-dialog .options=${options}></filament-link-spools-dialog>`;
}
