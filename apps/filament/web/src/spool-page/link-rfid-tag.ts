import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { stalePlacement } from "../data/placement-review";
import { keys, readValue, resource } from "../data/query";
import { getUnlinkedSlots, slotName, type UnlinkedSlot } from "../data/rfid-tags";
import type { Changed } from "../data/spool-changes";
import { spoolDialog } from "./dialog";
import { loading, problem, taskProblem } from "./markup";
import { Task } from "./task";

type RfidOptions = {
  onLink: (slot: UnlinkedSlot) => Promise<Changed<unknown>>;
  onLinked?: () => void;
  onClose: () => void;
  scope?: string;
};

class LinkRfidTag extends LitElement {
  static override properties = { options: { attribute: false } };
  declare options: RfidOptions;
  private readonly slots = new ResourceController<UnlinkedSlot[]>(this);
  private readonly task = new Task(this);

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.slots.use(runtimeFor(this.ownerDocument), resource(keys.unlinkedSlots, getUnlinkedSlots));
  }

  protected override render() {
    const { value: slots, error } = readValue(this.slots.value);
    const scope = this.options.scope ?? "filament-spool-detail";
    return spoolDialog({
      title: "Link an RFID tag",
      detail: "Choose the slot this spool is in. Linking the tag also places the spool there.",
      className: "rfid-dialog",
      scope,
      onClose: this.close,
      body: html`
        ${!slots && !error ? loading() : nothing}
        ${slots?.length ? html`<ul class="rfid-choices ${scope}-rfid-choices">${slots.map((slot) => this.row(slot, scope))}</ul>` : nothing}
        ${
          slots
            ? html`<p class="rfid-note ${scope}-rfid-note">Not listed? Load the spool in an AMS so the printer can read its tag.
          A tag already on another spool is not listed; remove it from that spool first.</p>`
            : nothing
        }
        ${
          error
            ? problem(
                slots
                  ? "The printers' slots may be out of date."
                  : "The printers' slots could not be read. Reload the page to try again.",
              )
            : nothing
        }
        ${taskProblem(this.task)}
        <div class="spool-actions ${scope}-actions">
          <button type="button" class="pill secondary ${scope}-pill" ?disabled=${this.task.busy} @click=${this.close}>Cancel</button>
        </div>`,
    });
  }

  private row(slot: UnlinkedSlot, scope: string) {
    const name = slotName(slot.place, slot.position);
    return html`<li class=${`${scope}-rfid-choice`}><span class=${`${scope}-list-text`}>
      <strong class=${`${scope}-strong`}>${name}</strong><small class=${`${scope}-note`}>${[slot.filament, slot.brand].filter(Boolean).join(" · ")}</small>
      ${slot.placed ? html`<small class=${`${scope}-note`}>Placing a different spool moves ${slot.placed} to Holding.</small>` : nothing}</span>
      <button type="button" class="text-link ${scope}-text-link" ?disabled=${this.task.busy || this.task.error?.code === stalePlacement} aria-label=${`Link ${name}`}
        @click=${() => this.link(slot)}>Link</button></li>`;
  }

  private readonly close = () => {
    if (!this.task.busy) this.options.onClose();
  };

  private link(slot: UnlinkedSlot) {
    if (this.task.error?.code === stalePlacement) return;
    void this.task.run(
      () => this.options.onLink(slot),
      () => this.options.onLinked?.(),
    );
  }
}

customElements.define("filament-link-rfid-tag", LinkRfidTag);

export function linkRfidTagDialog(options: RfidOptions) {
  return html`<filament-link-rfid-tag .options=${options}></filament-link-rfid-tag>`;
}
