import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { amount } from "../add-spool/form";
import { grams } from "../data/format";
import { keys, readValue, resource } from "../data/query";
import { addReusableSpool, getReusableSpools, putOnSpool, type ReusableSpool } from "../data/spool-changes";
import { nameOf } from "../data/spool-names";
import type { Spool } from "../data/spools";
import { spoolDialog } from "./dialog";
import { actions, loading, problem, spoolId, taskProblem, valueFrom } from "./markup";
import { Task } from "./task";

const boughtAs = { spool: "bought as a spool", cardboard: "bought on cardboard", refill: "bought as a refill" };

class ReusableType extends LitElement {
  static override properties = { options: { attribute: false } };
  declare options: AddOptions;
  private expanded = false;
  private name = "";
  private empty = "";
  private readonly task = new Task(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const {
      label = "+ Add a reusable spool type",
      className = "reusable-add",
      scope = "filament-spool-detail",
    } = this.options;
    if (!this.expanded)
      return html`<button type="button" class="${className} ${scope}-reusable-add" @click=${this.open}>${label}</button>`;
    return html`<div class="reusable-new ${scope}-reusable-new">
      <label class=${`${scope}-field`}><span>Name</span><input class=${`${scope}-input`} .value=${this.name}
        @input=${(event: Event) => {
          this.name = valueFrom(event);
        }}></label>
      <label class=${`${scope}-field`}><span>Empty weight</span><input class=${`${scope}-input`} inputmode="decimal" .value=${this.empty}
        @input=${(event: Event) => {
          this.empty = valueFrom(event);
        }}></label>
      <button type="button" class="pill secondary ${scope}-pill" ?disabled=${this.task.busy} @click=${this.add}>Add</button>
      ${taskProblem(this.task)}
    </div>`;
  }

  private open() {
    this.expanded = true;
    this.requestUpdate();
  }

  private add() {
    const name = this.name.trim();
    const weight = amount(this.empty, "g");
    if (!name) return this.task.fail("Name the reusable spool.", "no_name");
    if (weight === null || Number.isNaN(weight))
      return this.task.fail("Enter its empty weight in grams.", "invalid_weight");
    void this.task.run(
      () => addReusableSpool(name, weight),
      (type) => {
        this.options.onAdded?.(type);
        this.expanded = false;
        this.name = "";
        this.empty = "";
      },
    );
  }
}

type AddOptions = { onAdded?: (type: ReusableSpool) => void; label?: string; className?: string; scope?: string };

customElements.define("filament-reusable-type", ReusableType);

export function addType(options: AddOptions = {}) {
  return html`<filament-reusable-type .options=${options}></filament-reusable-type>`;
}

class PutOn extends LitElement {
  static override properties = { spool: { attribute: false }, onClose: { attribute: false } };
  declare spool: Spool;
  declare onClose: () => void;
  private readonly types = new ResourceController<ReusableSpool[]>(this);
  private readonly task = new Task(this);
  private readonly name = spoolId();
  private chosen: string | null = null;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (changes.has("spool") && !changes.get("spool")) {
      this.types.use(runtimeFor(this.ownerDocument), resource(keys.reusableSpools, getReusableSpools));
    }
  }

  protected override render() {
    const { spool, task } = this;
    if (!spool.bought_as) return nothing;
    const { value, error } = readValue(this.types.value);
    const filament = spool.filament ? `${spool.filament.brand} ${spool.filament.name} · ` : "";
    const name = spool.color?.name ?? "Unknown color";
    const pick = this.pick();
    return spoolDialog({
      title: spool.holder
        ? `Move spool ${nameOf(spool)} to another spool`
        : `Put spool ${nameOf(spool)} on a reusable spool`,
      detail: `${filament}${name} · ${boughtAs[spool.bought_as]} · ${grams(spool.remaining_grams)} of filament`,
      className: "put-on",
      onClose: this.close,
      body: html`<form class="spool-form filament-spool-detail-form" @submit=${this.submit} novalidate>
        ${!value && !error ? loading() : nothing}
        ${this.picker(value ?? [], pick)}
        ${error ? problem(value ? "The reusable spools may be out of date." : "The reusable spools could not be read. Reload the page to try again.") : nothing}
        ${pick ? after(spool.remaining_grams, pick.empty_grams) : nothing}
        ${taskProblem(task)}
        ${actions(this.close, spool.holder ? "Move" : "Put on spool", "Saving…", task)}
      </form>`,
    });
  }

  private picker(types: readonly ReusableSpool[], pick: ReusableSpool | undefined) {
    return html`<fieldset class="reusable-spools filament-spool-detail-reusable-spools"><legend class="filament-inventory-visually-hidden">Reusable spools</legend>
      ${types.map(
        (type) => html`<label class="reusable-option filament-spool-detail-reusable-option">
        <input type="radio" class="filament-spool-detail-radio" name=${this.name} value=${type.id} .checked=${pick?.id === type.id}
          @change=${() => this.select(type.id)}>
        <span class="filament-spool-detail-reusable-name"><strong>${type.name}</strong>
          <small class="filament-spool-detail-note">${grams(type.empty_grams)} empty</small></span>
      </label>`,
      )}
      ${addType({ onAdded: (type) => this.select(type.id) })}
    </fieldset>`;
  }

  private select(id: string) {
    this.chosen = id;
    this.requestUpdate();
  }

  private readonly close = () => {
    if (!this.task.busy) this.onClose();
  };

  private pick() {
    const { holder } = this.spool;
    const id = this.chosen ?? (holder?.kind === "reusable" ? holder.id : null);
    return readValue(this.types.value).value?.find((type) => type.id === id);
  }

  private readonly submit = (event: SubmitEvent) => {
    event.preventDefault();
    const pick = this.pick();
    if (!pick) return this.task.fail("Choose a reusable spool.", "no_holder");
    void this.task.run(() => putOnSpool(this.spool.code, pick.id), this.onClose);
  };
}

function after(filament: number, empty: number) {
  return html`<div class="spool-after filament-spool-detail-after"><h3 class="filament-spool-detail-key">After this</h3>
    <p>Empty spool ${grams(empty)} · filament left ${grams(filament)} · on the scale ${grams(empty + filament)}</p>
    <p class="spool-note filament-spool-detail-note">The filament left doesn’t change. Weighing uses the new empty weight.</p>
  </div>`;
}

customElements.define("filament-detail-put-on", PutOn);

export function putOnDialog(spool: Spool, onClose: () => void) {
  return html`<filament-detail-put-on .spool=${spool} .onClose=${onClose}></filament-detail-put-on>`;
}
