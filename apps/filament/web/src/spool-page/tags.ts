import { html, LitElement, nothing } from "lit";
import { day } from "../data/format";
import { addTag, removeTag } from "../data/spool-changes";
import type { Spool, SpoolTag } from "../data/spools";
import { capabilities } from "../host";
import { spoolDialog } from "./dialog";
import { actions, taskProblem, valueFrom } from "./markup";
import { Task } from "./task";

const shortened = (value: string, start: number, end: number) =>
  value.length > start + end + 1 ? `${value.slice(0, start)}…${value.slice(-end)}` : value;

function tagDetail(tag: SpoolTag, narrow: boolean): string {
  if (tag.released_at) return `Released on ${day(tag.released_at)}, free for another spool`;
  if (tag.kind !== "nfc") return `${narrow ? "" : "Tag "}${shortened(tag.value, 4, 4)} · from the AMS`;
  return narrow ? shortened(tag.value, 8, 3) : tag.value;
}

class Tags extends LitElement {
  static override properties = {
    spool: { attribute: false },
    narrow: { attribute: false },
    onAdd: { attribute: false },
    onLink: { attribute: false },
  };
  declare spool: Spool;
  declare narrow: boolean;
  declare onAdd: () => void;
  declare onLink: () => void;
  private readonly task = new Task(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { spool, narrow } = this;
    const printers = capabilities().printers;
    const archived = spool.archived_at !== null;
    const tags = printers ? spool.tags : spool.tags.filter((tag) => tag.kind === "nfc");
    const canLink = printers && !archived && !tags.some((tag) => tag.kind !== "nfc" && !tag.released_at);
    return html`<section class="spool-panel spool-list filament-spool-detail-panel" aria-label="Tags">
      <header class="filament-spool-detail-panel-header"><h2 class="filament-spool-detail-panel-title">Tags</h2>
        ${archived ? nothing : html`<button type="button" class="text-link filament-spool-detail-text-link" @click=${this.onAdd}>${narrow ? "Add" : "Add a tag"}</button>`}
      </header>
      <ul class="filament-spool-detail-list">
        <li class="filament-spool-detail-list-row"><span class="filament-spool-detail-list-text">
          <strong class="filament-spool-detail-strong">QR label</strong><small class="filament-spool-detail-list-note">${archived ? "Still opens this spool" : "Opens this spool"}</small></span>
          <span>${spool.code}</span></li>
        ${
          canLink
            ? html`<li class="filament-spool-detail-list-row"><span class="filament-spool-detail-list-text">
          <strong class="filament-spool-detail-strong">RFID tag</strong><small class="filament-spool-detail-list-note">None yet</small></span>
          <button type="button" class="text-link filament-spool-detail-text-link" @click=${this.onLink}>Link from slot…</button></li>`
            : nothing
        }
        ${tags.map((tag) => this.row(tag))}
      </ul>${taskProblem(this.task)}
    </section>`;
  }

  private row(tag: SpoolTag) {
    const kind = tag.kind === "nfc" ? "NFC" : "RFID";
    return html`<li class="filament-spool-detail-list-row"><span class="filament-spool-detail-list-text">
      <strong class="filament-spool-detail-strong">${kind} tag</strong>
      <small class="filament-spool-detail-list-note" title=${tag.value}>${tagDetail(tag, this.narrow)}</small></span>
      ${
        tag.released_at
          ? html`<span>—</span>`
          : html`
        <button type="button" class="text-link filament-spool-detail-text-link" ?disabled=${this.task.busy}
          aria-label=${`Remove ${kind} tag ${tag.value}`} @click=${() => this.removeTag(tag)}>Remove</button>`
      }
    </li>`;
  }

  private removeTag(tag: SpoolTag) {
    void this.task.run(
      () => removeTag(this.spool.code, tag.id),
      () => {},
    );
  }
}

class AddTag extends LitElement {
  static override properties = { code: { attribute: false }, onClose: { attribute: false } };
  declare code: string;
  declare onClose: () => void;
  private value = "";
  private readonly task = new Task(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return spoolDialog({
      title: "Add a tag",
      detail: capabilities().printers
        ? "An NFC tag stuck on this spool. RFID tags are linked by the printer when the spool is loaded."
        : "An NFC tag stuck on this spool.",
      className: "add-tag",
      onClose: this.close,
      body: html`<form class="spool-form filament-spool-detail-form" @submit=${this.submit} novalidate>
        <label class="filament-spool-detail-field"><span>NFC tag ID</span>
          <input class="filament-spool-detail-input" .value=${this.value} placeholder="Type its ID" autocomplete="off" spellcheck="false"
          @input=${(event: Event) => {
            this.value = valueFrom(event);
          }}></label>
        <p class="spool-note filament-spool-detail-note">A USB NFC reader that types the tag ID works in this field too. A tag already on another
          spool is refused until that spool is used up or the tag is removed from it.</p>
        ${taskProblem(this.task)}${actions(this.close, "Add tag", "Adding…", this.task)}
      </form>`,
    });
  }

  private readonly close = () => {
    if (!this.task.busy) this.onClose();
  };

  private readonly submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (!this.value.trim()) return this.task.fail("Type the tag's ID.", "no_tag");
    void this.task.run(() => addTag(this.code, this.value), this.onClose);
  };
}

customElements.define("filament-detail-tags", Tags);
customElements.define("filament-detail-add-tag", AddTag);

export function tagsCard(spool: Spool, narrow: boolean, onAdd: () => void, onLink: () => void) {
  return html`<filament-detail-tags .spool=${spool} .narrow=${narrow} .onAdd=${onAdd} .onLink=${onLink}></filament-detail-tags>`;
}

export function addTagDialog(code: string, onClose: () => void) {
  return html`<filament-detail-add-tag .code=${code} .onClose=${onClose}></filament-detail-add-tag>`;
}
