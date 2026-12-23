import { html, nothing } from "lit";
import { assignSpool, type Choice, destination, type Target } from "../data/assignment";
import { codesText, listedText } from "../data/spool-names";
import { spoolDialog } from "../spool-page/dialog";
import { banner } from "../ui";

/** Data on this draft is the snapshot the person confirmed, not a new live slot report. */
export class AssignmentConfirmation {
  private link = false;
  private busy = false;
  private error: string | null = null;

  constructor(
    readonly target: Target,
    readonly choice: Choice,
    private readonly update: () => void,
    private readonly done: () => void,
  ) {}

  private async save() {
    if (this.busy) return;
    this.busy = true;
    this.error = null;
    this.update();
    try {
      const result = await assignSpool(this.target, this.choice, this.link);
      if (result.ok) this.done();
      else this.error = result.error;
    } catch {
      this.error = "The assignment could not be saved. Try again.";
    } finally {
      this.busy = false;
      this.update();
    }
  }

  render(stale: boolean, back: () => void, close: () => void, scope: string) {
    const { chip, from } = this.choice;
    const { name, report, occupants } = destination(this.target);
    const here = occupants.includes(chip.code);
    const label = listedText(chip.color?.name, chip.code);
    return spoolDialog({
      title: `${here ? "Link" : "Move"} ${label} here?`,
      detail: here ? `Already in ${name}.` : `From ${from} to ${name}.`,
      scope,
      onClose: () => {
        if (!this.busy) close();
      },
      body: html`<div class="${scope}-form spool-form">
        ${placementNote(
          this.target.place.kind === "dryer",
          occupants.filter((code) => code !== chip.code),
        )}
        ${report?.rfid_tag ? this.linkField(scope) : nothing}
        ${stale ? banner("The spool or place changed. Close the dialog and choose again.", "stale") : nothing}
        ${this.error ? banner(this.error) : nothing}
        <div class="${scope}-actions-end spool-actions">
          <button type="button" class="filament-inventory-pill pill secondary" ?disabled=${this.busy} @click=${back}>Back</button>
          <button type="button" class="filament-inventory-pill pill primary" ?disabled=${this.busy || stale || (here && !this.link)}
            @click=${() => this.save()}>
            ${this.busy ? "Saving…" : here ? "Link RFID tag" : "Move here"}
          </button>
        </div>
      </div>`,
    });
  }

  private linkField(scope: string) {
    return html`<label class="${scope}-place-check place-check">
      <input type="checkbox" class=${`${scope}-place-checkbox`} .checked=${this.link} ?disabled=${this.busy} @change=${(
        event: Event,
      ) => {
        if (event.target instanceof HTMLInputElement) this.link = event.target.checked;
        this.update();
      }} />
      Also link the RFID tag read in this position to this spool
    </label>
    <p class="${scope}-note place-note">
      Linking lets Prism3D recognise this spool whenever a printer reads the tag. Leave this off if you are not
      sure the tag belongs to this spool.
    </p>`;
  }
}

function placementNote(dryer: boolean, displaced: string[]) {
  if (dryer) return html`<p>Moving a spool here does not record a drying run.</p>`;
  return html`<p>This records where the spool is. It does not load filament or send anything to the printer.</p>
    ${displaced.length ? html`<p>Moving this spool sends ${codesText(displaced)} to Holding.</p>` : nothing}`;
}
