import { html, LitElement, nothing } from "lit";
import { day, weight } from "../data/format";
import { receiveHref } from "../data/on-order";
import { MY_SPOOLS } from "../data/remembered-search";
import { removeSpool, restoreSpool, unremoveSpool } from "../data/spool-changes";
import { HOLDING, type Spool } from "../data/spools";
import { capabilities } from "../host";
import { link } from "../link";
import { taskProblem, valueFrom } from "./markup";
import { Task } from "./task";
import { scaleLabel, weighingOf } from "./weight";

export function spoolStatus(spool: Spool) {
  const badge = statusOf(spool);
  return badge
    ? html`<span class="status-pill filament-spool-detail-status">
    <span class="status-dot filament-spool-detail-dot ${badge.tone}" aria-hidden="true"></span>
    ${badge.text}</span>`
    : nothing;
}

function statusOf(spool: Spool) {
  if (spool.on_order) return { tone: "none", text: "On order" };
  if (spool.removed_at) return { tone: "removed", text: "Removed" };
  if (spool.archived_at) return { tone: "used", text: spool.archive_reason ? "Archived" : "Used up" };
  const kind = spool.place?.kind;
  if (kind === "ams" || kind === "external") return { tone: "printing", text: "In a printer" };
  if (kind === "dryer") return { tone: "drying", text: "Drying" };
  return spool.place ? null : { tone: "none", text: HOLDING };
}

export function receiveLink(code: string) {
  return link(receiveHref([code]), "Receive", { className: "pill primary filament-spool-detail-pill" });
}

export function onOrder(spool: Spool) {
  if (!spool.on_order) return nothing;
  return html`<section class="spool-used-up filament-spool-detail-archive" aria-label="On order">
    <div class="spool-used-up-row filament-spool-detail-archive-row">
      <div class="filament-spool-detail-holder-text">
        <p class="spool-used-up-title filament-spool-detail-strong">On order · ${weight(spool.starting_grams)} · No place assigned</p>
        <p class="spool-note filament-spool-detail-note">Unavailable for ${capabilities().printers ? "AMS matching, " : ""}usage and drying until received.</p></div>
      <div class="spool-used-up-actions filament-spool-detail-where-actions">${receiveLink(spool.code)}
        ${link(`${MY_SPOOLS}?ordered=true`, "Back to on order", { className: "pill secondary filament-spool-detail-pill" })}</div>
    </div>
  </section>`;
}

const archiveReasons: Readonly<Record<string, string>> = {
  given_away: "Given away",
  damaged: "Damaged",
  other: "Archived",
};

class ArchivedSpool extends LitElement {
  static override properties = { spool: { attribute: false } };
  declare spool: Spool;
  private asking = false;
  private scale = "";
  private left = "";
  private readonly task = new Task(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { spool } = this;
    if (!spool.archived_at) return nothing;
    return spool.removed_at ? this.removed(spool.removed_at, spool.archived_at) : this.archived(spool.archived_at);
  }

  private removed(removedAt: string, archivedAt: string) {
    return html`<section class="spool-used-up filament-spool-detail-archive" aria-label="Removed">
      <div class="spool-used-up-row filament-spool-detail-archive-row">
        <div class="filament-spool-detail-holder-text">
          <p class="spool-used-up-title filament-spool-detail-strong">Removed on ${day(removedAt)} · used up on ${day(archivedAt)}</p>
          <p class="spool-note filament-spool-detail-note">It no longer shows in My spools, Used up, search or any spool picker.
            Its prints still name it and open this page. Restore brings it back to Used up.</p></div>
        <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${this.task.busy} @click=${this.unremove}>
          ${this.task.busy ? "Restoring…" : "Restore"}
        </button>
      </div>${taskProblem(this.task)}
    </section>`;
  }

  private archived(archivedAt: string) {
    const reason = this.spool.archive_reason;
    const title = reason ? (archiveReasons[reason] ?? "Archived") : "Used up";
    return html`<section class="spool-used-up filament-spool-detail-archive" aria-label="Used up">
      <div class="spool-used-up-row filament-spool-detail-archive-row">
        <div class="filament-spool-detail-holder-text">
          <p class="spool-used-up-title filament-spool-detail-strong">${title} on ${day(archivedAt)}</p>
          <p class="spool-note filament-spool-detail-note">Archived: it no longer shows in My spools, Places, totals or Spoolman’s lists.
            Remove it to take it out of Used up, search and spool pickers too.</p></div>
        ${
          this.asking
            ? nothing
            : html`<div class="spool-used-up-actions filament-spool-detail-where-actions">
          <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${this.task.busy} @click=${this.removeArchived}>Remove</button>
          <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${this.task.busy} @click=${this.ask}>Not used up after all</button>
        </div>`
        }
      </div>${this.asking ? this.putBack() : nothing}${taskProblem(this.task)}
    </section>`;
  }

  private ask() {
    this.asking = true;
    this.task.reset();
    this.requestUpdate();
  }

  private removeArchived() {
    void this.task.run(
      () => removeSpool(this.spool.code),
      () => {},
    );
  }

  private unremove() {
    void this.task.run(
      () => unremoveSpool(this.spool.code),
      () => {},
    );
  }

  private restore(event: SubmitEvent) {
    event.preventDefault();
    const checked = weighingOf(this.scale, this.left);
    if (!checked.ok) return this.task.fail(checked.error, checked.code);
    void this.task.run(
      () => restoreSpool(this.spool.code, checked.weighing),
      () => {},
    );
  }

  private putBack() {
    return html`<form class="spool-weigh filament-spool-detail-form" aria-label="Not used up after all" @submit=${this.restore} novalidate>
      <div class="spool-weigh-fields filament-spool-detail-form-row">
        <label class="filament-spool-detail-field"><span>${scaleLabel(this.spool)}</span><input class="filament-spool-detail-input" inputmode="decimal" .value=${this.scale}
          @input=${(event: Event) => {
            this.scale = valueFrom(event);
          }}></label>
        <label class="filament-spool-detail-field"><span>Or set what is left</span><input class="filament-spool-detail-input" inputmode="decimal" .value=${this.left}
          @input=${(event: Event) => {
            this.left = valueFrom(event);
          }}></label>
        <button type="submit" class="pill primary filament-spool-detail-pill" ?disabled=${this.task.busy}>${this.task.busy ? "Putting back…" : "Put back"}</button>
      </div>
      <p class="spool-note filament-spool-detail-note">Its NFC${capabilities().printers ? " and RFID" : ""} tags stay released; link them again if it keeps them.</p>
    </form>`;
  }
}

customElements.define("filament-detail-archived", ArchivedSpool);

export function archivedSpool(spool: Spool) {
  return spool.archived_at ? html`<filament-detail-archived .spool=${spool}></filament-detail-archived>` : nothing;
}
