import { html, LitElement, nothing } from "lit";
import { addPlace, deletePlace, editPlace } from "../data/places";
import { capabilities } from "../host";
import { spoolDialog } from "../spool-page/dialog";
import { banner } from "../ui";
import { dialogScope } from "./dialog-scope";
import {
  checked,
  type Draft,
  draftFor,
  type Editable,
  formOf,
  gridFields,
  inputValue,
  kindFields,
  type Refusal,
} from "./place-form-fields";

const ADD = "Somewhere you keep spools. AMS units and external holders come from what your printers report.";
const RENAME = "An AMS keeps its kind and positions. Only its name changes.";

class PlaceForm extends LitElement {
  static override properties = {
    place: { attribute: false },
    onDeleted: { attribute: false },
    onClose: { attribute: false },
  };
  declare place: Editable | null;
  declare onDeleted: (() => void) | undefined;
  declare onClose: (() => void) | undefined;
  private draft = draftFor(null);
  private error: Refusal | null = null;
  private busy = false;

  constructor() {
    super();
    this.place = null;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: Map<keyof PlaceForm, unknown>) {
    const before = changes.get("place");
    if (changes.has("place") && (!isEditable(before) || before.code !== this.place?.code)) {
      this.draft = draftFor(this.place);
      this.error = null;
    }
  }

  private change(patch: Partial<Draft>) {
    this.draft = { ...this.draft, ...patch };
    this.error = null;
    this.requestUpdate();
  }

  private close = () => {
    if (!this.busy && this.isConnected) this.onClose?.();
  };

  private save = async (event: SubmitEvent) => {
    event.preventDefault();
    const place = this.place;
    const form = formOf(this.draft, place);
    if ("error" in form) {
      this.error = form;
      this.requestUpdate();
      return;
    }
    await this.write(() => (place ? editPlace(place.code, form) : addPlace(form)));
  };

  private removePlace = async () => {
    const place = this.place;
    if (place) await this.write(() => deletePlace(place.code), this.onDeleted);
  };

  private async write(perform: () => Promise<{ ok: true } | { ok: false; error: string }>, done?: () => void) {
    if (this.busy) return;
    const code = this.place?.code;
    this.busy = true;
    this.requestUpdate();
    try {
      const result = await perform();
      if (!this.isConnected || code !== this.place?.code) return;
      this.busy = false;
      if (!result.ok) this.error = { error: result.error };
      else {
        done?.();
        this.close();
      }
    } catch {
      if (code === this.place?.code) this.error = { error: "The change could not be saved. Try again." };
    } finally {
      this.busy = false;
      this.requestUpdate();
    }
  }

  protected override render() {
    const place = this.place;
    const action = place?.kind === "ams" ? "Rename" : "Edit";
    return spoolDialog({
      title: place ? `${action} ${place.name}` : "Add a place",
      detail: action === "Rename" ? RENAME : capabilities().printers ? ADD : "Somewhere you keep spools.",
      className: "place-dialog",
      scope: dialogScope(this),
      onClose: this.close,
      body: this.fields(),
    });
  }

  private fields() {
    const { kind, name, grid, dehumidifier } = this.draft;
    const scope = dialogScope(this);
    return html`<form class="${scope}-form spool-form" @submit=${this.save} novalidate>
      ${this.place ? nothing : kindFields(kind, (value) => this.change({ kind: value }), scope)}
      <label class=${`${scope}-field`}><span>Name</span>
        <input class=${`${scope}-input`} .value=${name} @input=${(event: Event) => this.change({ name: inputValue(event) })} />
      </label>
      ${kind === "dryer" || this.place?.kind === "ams" ? nothing : gridFields(grid, (value) => this.change({ grid: value }), scope)}
      ${
        kind === "cabinet"
          ? html`<label class="${scope}-place-check place-check">
        <input type="checkbox" class=${`${scope}-place-checkbox`} .checked=${dehumidifier}
          @change=${(event: Event) => this.change({ dehumidifier: checked(event) })} />
        It has a dehumidifier
      </label>`
          : nothing
      }
      ${this.error ? banner(this.error.error, this.error.code) : nothing}
      ${this.actions()}
    </form>`;
  }

  private actions() {
    return html`<div class="${dialogScope(this)}-actions-end spool-actions">
      ${
        this.place
          ? html`<button type="button" class="filament-inventory-pill pill secondary danger" ?disabled=${this.busy} @click=${this.removePlace}>
        Delete place
      </button>`
          : nothing
      }
      <button type="button" class="filament-inventory-pill pill secondary" ?disabled=${this.busy} @click=${this.close}>Cancel</button>
      <button type="submit" class="filament-inventory-pill pill primary" ?disabled=${this.busy}>
        ${this.busy ? "Saving…" : this.place ? "Save" : "Add place"}
      </button>
    </div>`;
  }
}

function isEditable(input: unknown): input is Pick<Editable, "code"> {
  return typeof input === "object" && input !== null && "code" in input && typeof input.code === "string";
}

customElements.define("filament-place-form", PlaceForm);
