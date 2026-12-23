import { html, LitElement, nothing } from "lit";
import { amount } from "../add-spool/form";
import { grams } from "../data/format";
import { type ArchiveReason, archiveSpool, editSpool, type SpoolEdit, useUpSpool } from "../data/spool-changes";
import type { Spool } from "../data/spools";
import { capabilities } from "../host";
import { deleteDialog } from "./delete-spool";
import { spoolDialog } from "./dialog";
import { actions, chip, taskProblem, valueFrom } from "./markup";
import { boughtAs } from "./purchase";
import { Task } from "./task";

function formOf(spool: Spool) {
  return {
    starting: String(spool.starting_grams),
    empty: spool.holder?.kind === "own" ? String(spool.holder.empty_grams) : "",
    bought: spool.bought_on ?? "",
    seller: spool.seller ?? "",
    orderNumber: spool.order_number ?? "",
    price: spool.price ?? "",
    lot: spool.lot ?? "",
    notes: spool.notes ?? "",
  };
}

type Form = ReturnType<typeof formOf>;
const onOwnSpool = (spool: Spool) => spool.holder?.kind === "own" || (!spool.holder && spool.bought_as !== "refill");
const filled = (text: string) => text.trim() || null;

function editOf(form: Form, spool: Spool): { ok: true; edit: SpoolEdit } | { ok: false; error: string; code: string } {
  const starting = amount(form.starting, "g");
  if (starting === null || Number.isNaN(starting)) {
    return { ok: false, error: "Enter the starting weight in grams.", code: "invalid_starting_weight" };
  }
  const empty = onOwnSpool(spool) ? amount(form.empty, "g") : null;
  if (Number.isNaN(empty))
    return { ok: false, error: "Enter the empty spool's weight in grams.", code: "invalid_empty_weight" };
  const price = amount(form.price, "$");
  if (Number.isNaN(price))
    return { ok: false, error: "Enter the price as a number, such as 24.99.", code: "invalid_price" };
  return {
    ok: true,
    edit: {
      starting_weight_grams: starting,
      ...(empty !== null ? { empty_spool_weight_grams: empty } : {}),
      bought_on: filled(form.bought),
      seller: filled(form.seller),
      order_number: filled(form.orderNumber),
      price,
      currency: price === null ? null : (spool.currency ?? "USD"),
      lot: filled(form.lot),
      notes: filled(form.notes),
    },
  };
}

const reasons: readonly [ArchiveReason, string][] = [
  ["given_away", "Given away"],
  ["damaged", "Damaged"],
  ["other", "Other"],
];

class EditPurchase extends LitElement {
  static override properties = {
    spool: { attribute: false },
    subtitle: { attribute: false },
    onDeleted: { attribute: false },
    onClose: { attribute: false },
  };
  declare spool: Spool;
  declare subtitle: string;
  declare onDeleted: () => void;
  declare onClose: () => void;
  private draft: Form | undefined;
  private reason: ArchiveReason | null = null;
  private confirming = false;
  private readonly edit = new Task(this);
  private readonly finish = new Task(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { spool } = this;
    if (!spool.bought_as) return nothing;
    this.draft ??= formOf(spool);
    const draft = this.draft;
    return spoolDialog({
      title: `Edit purchase · ${spool.color?.name ?? "Unknown color"}`,
      detail: this.subtitle,
      className: "edit-spool",
      onClose: this.close,
      body: html`${this.form(draft, boughtAs[spool.bought_as])}
        ${this.finished()}
        ${this.confirming ? deleteDialog(spool, this.onDeleted, this.cancelDelete) : nothing}`,
    });
  }

  private form(draft: Form, bought: string) {
    const input = (
      key: keyof Form,
      label: string,
      type: "text" | "date" = "text",
    ) => html`<label class="filament-spool-detail-field"><span>${label}</span>
      <input class="filament-spool-detail-input" type=${type} .value=${draft[key]} @input=${(event: Event) => {
        draft[key] = valueFrom(event);
      }}>
    </label>`;
    return html`<form class="spool-form filament-spool-detail-form" @submit=${(event: SubmitEvent) => this.save(event, draft)} novalidate>
      <p class="spool-bought-as filament-spool-detail-bought-as">Purchased as <span class="chip on filament-spool-detail-chip">${bought}</span></p>
      <div class="spool-form-row filament-spool-detail-form-row">${input("starting", "Starting weight")}
        ${onOwnSpool(this.spool) ? input("empty", "Empty spool") : nothing}</div>
      <div class="spool-form-row filament-spool-detail-form-row">${input("seller", "Purchased from")}${input("orderNumber", "Purchase order number")}</div>
      <div class="spool-form-row filament-spool-detail-form-row">${input("price", "Price")}${input("bought", "Purchased on", "date")}</div>
      ${input("lot", "Lot")}${input("notes", "Notes")}
      <p class="spool-note filament-spool-detail-note">Weight, place, print settings and tags are changed on the spool page.</p>
      ${taskProblem(this.edit)}${actions(this.close, "Save", "Saving…", this.edit, this.finish.busy)}
    </form>`;
  }

  private finished() {
    const { spool } = this;
    const inUse = spool.archived_at === null;
    return html`
      <details class="spool-finished filament-spool-detail-finished"><summary class="filament-spool-detail-summary">Finished with it
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg>
      </summary>
        ${inUse ? this.usedUp() : nothing}
        ${inUse && spool.remaining_grams > 0 ? this.archive() : nothing}
        <div class="spool-finish-row filament-spool-detail-finish-row">
          <div class="filament-spool-detail-holder-text"><h4 class="danger filament-spool-detail-strong">Delete</h4>
            <p class="filament-spool-detail-note">For a mistake, such as a spool added twice. Its prints and drying runs move to a spool you choose.</p></div>
          <button type="button" class="pill secondary danger filament-spool-detail-pill" ?disabled=${this.busy} @click=${this.confirmDelete}>Delete…</button>
        </div>
      </details>${taskProblem(this.finish)}`;
  }

  private usedUp() {
    return html`<div class="spool-finish-row filament-spool-detail-finish-row">
      <div class="filament-spool-detail-holder-text"><h4 class="filament-spool-detail-strong">Mark as used up</h4>
        <p class="filament-spool-detail-note">Sets it to 0 g and archives it, whatever the scale says.
        Its NFC${capabilities().printers ? " and RFID" : ""} tags are released.</p></div>
      <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${this.busy} @click=${this.useUp}>Mark as used up</button>
    </div>`;
  }

  private archive() {
    return html`<div class="spool-finish-row archive filament-spool-detail-finish-row">
      <div class="filament-spool-detail-holder-text"><h4 class="filament-spool-detail-strong">Archive with ${grams(this.spool.remaining_grams)} left</h4>
        <p class="filament-spool-detail-note">For a spool that leaves while it still has filament. It is kept, like a used-up spool.</p></div>
      <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${this.busy} @click=${this.archiveSpool}>Archive</button>
      <div class="spool-reason filament-spool-detail-reason" role="group" aria-label="Why"><span class="filament-spool-detail-note">Why</span>
        ${reasons.map(([value, label]) => chip(label, this.reason === value, () => this.chooseReason(value)))}
      </div>
    </div>`;
  }

  private get busy() {
    return this.edit.busy || this.finish.busy;
  }
  private readonly close = () => {
    if (!this.busy) this.onClose();
  };
  private readonly cancelDelete = () => {
    this.confirming = false;
    this.requestUpdate();
  };

  private chooseReason(reason: ArchiveReason) {
    this.reason = reason;
    this.requestUpdate();
  }

  private readonly confirmDelete = () => {
    this.confirming = true;
    this.requestUpdate();
  };

  private readonly useUp = () => {
    void this.finish.run(() => useUpSpool(this.spool.code), this.onClose);
  };

  private readonly archiveSpool = () => {
    const reason = this.reason;
    if (!reason) return this.finish.fail("Choose why it is leaving: given away, damaged or other.", "no_reason");
    void this.finish.run(() => archiveSpool(this.spool.code, reason), this.onClose);
  };

  private save(event: SubmitEvent, draft: Form) {
    event.preventDefault();
    if (this.busy) return;
    const checked = editOf(draft, this.spool);
    if (!checked.ok) return this.edit.fail(checked.error, checked.code);
    void this.edit.run(() => editSpool(this.spool.code, checked.edit), this.onClose);
  }
}

customElements.define("filament-detail-edit-purchase", EditPurchase);

export function purchaseDialog(spool: Spool, subtitle: string, onClose: () => void, onDeleted: () => void) {
  return html`<filament-detail-edit-purchase .spool=${spool} .subtitle=${subtitle} .onClose=${onClose}
    .onDeleted=${onDeleted}></filament-detail-edit-purchase>`;
}
