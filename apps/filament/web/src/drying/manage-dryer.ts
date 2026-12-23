import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import type { Places } from "../data/places";
import { readValue } from "../data/query";
import { banner } from "../ui";
import "../places/assign-spool";
import { automaticClass, DryerEditor } from "./automatic-ui";
import "./detection-dialog";
import { dryingDialog } from "./dialog";
import { DryingElement } from "./editor";
import { placesResource } from "./stock";
import { linkClass, secondaryClass } from "./styles";

class ManageMenu extends DryerEditor {
  static override properties = { onDry: { attribute: false } };

  declare onDry: () => void;
  private readonly places = new ResourceController<Places>(this);
  private step: "menu" | "move" | "detect" = "menu";

  protected override willUpdate(changed: PropertyValues<this>) {
    super.willUpdate(changed);
    if (changed.has("code")) this.places.use(this.runtime, placesResource);
  }

  private move(step: ManageMenu["step"]) {
    this.step = step;
    this.requestUpdate();
  }

  protected override render() {
    if (this.runtime.session?.access.role !== "admin") return nothing;
    const { value, error } = this.dryer;
    const places = readValue(this.places.value);
    const place = places.value?.places.find(({ code }) => code === this.code);
    if (this.step === "move" && place) {
      return html`<filament-assign-spool .target=${{ place, position: null }} .onClose=${this.close}></filament-assign-spool>`;
    }
    if (this.step === "detect") {
      return html`<filament-detection-dialog .code=${this.code} .name=${this.name} .onClose=${this.close}></filament-detection-dialog>`;
    }
    return dryingDialog(this, {
      title: `Manage ${this.name}`,
      detail: "Dryer",
      className: automaticClass,
      onClose: this.close,
      body: html`<p>Moving a spool and recording a past run are separate actions.</p>
        ${places.error ? banner("Spools could not be read. Reopen to try again.", "unread_stock") : nothing}
        <button type="button" class=${secondaryClass} ?disabled=${!place || Boolean(places.error)}
          @click=${() => this.move("move")}>Move a spool here</button>
        <button type="button" class=${secondaryClass} @click=${() => {
          this.close();
          this.onDry();
        }}>Record drying</button>
        ${error ? banner("Detection settings could not be read. Reopen to try again.", "unread_detection") : nothing}
        ${
          value
            ? html`<button type="button" class=${secondaryClass} ?disabled=${Boolean(error)}
          @click=${() => this.move("detect")}>Automatic detection · ${value.config ? "On" : "Off"}</button>`
            : nothing
        }
        <button type="button" class=${linkClass} @click=${this.close}>Close</button>`,
    });
  }
}

class ManageDryer extends DryingElement {
  static override properties = {
    code: { type: String },
    name: { type: String },
    onDry: { attribute: false },
  };

  declare code: string;
  declare name: string;
  declare onDry: () => void;
  private openCode: string | null = null;

  protected override render() {
    return html`<button type="button" class=${secondaryClass} @click=${() => {
      this.openCode = this.code;
      this.requestUpdate();
    }}>Manage</button>
    ${
      this.openCode === this.code
        ? html`<filament-dryer-menu
      .code=${this.code} .name=${this.name} .onDry=${this.onDry}
      .onClose=${() => {
        this.openCode = null;
        this.requestUpdate();
      }}>
    </filament-dryer-menu>`
        : nothing
    }`;
  }
}

if (!customElements.get("filament-dryer-menu")) customElements.define("filament-dryer-menu", ManageMenu);
if (!customElements.get("filament-manage-dryer")) customElements.define("filament-manage-dryer", ManageDryer);

declare global {
  interface HTMLElementTagNameMap {
    "filament-manage-dryer": ManageDryer;
  }
}
