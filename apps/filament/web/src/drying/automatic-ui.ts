import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyDeclarations, type PropertyValues, type TemplateResult } from "lit";
import { peakText, targetText } from "../data/assisted";
import { type Dryer, type DryerChange, dryerMutation, dryerResource, type Session } from "../data/automatic-drying";
import { measured } from "../data/drying";
import { readValue } from "../data/query";
import { banner } from "../ui";
import { dryingDialog } from "./dialog";
import { DryingEditor, type SaveState } from "./editor";
import { actionsClass, dangerClass, dryingClass, secondaryClass } from "./styles";

export const automaticClass = dryingClass("automatic", "automatic");
export const sessionFactClass = dryingClass("session-fact");
export const sessionLabelClass = dryingClass("fact-label");
export const sessionActionsClass = dryingClass("session-actions", actionsClass);

export const reason = (session: Session) => (session.reason === "interrupted" ? "Finish unknown" : "Unassigned");
export const power = (session: Session) => (session.watts === null ? "Unavailable" : `${session.watts} W`);

export abstract class DryerEditor extends DryingEditor {
  static override properties: PropertyDeclarations = { code: { type: String }, name: { type: String } };

  declare code: string;
  declare name: string;
  private readonly meter = new ResourceController<Dryer>(this);

  protected override willUpdate(changed: PropertyValues<this>) {
    super.willUpdate(changed);
    if (changed.has("code")) {
      this.meter.use(this.runtime, this.code ? dryerResource(this.code) : undefined);
      this.change.reset();
    }
  }

  protected get dryer() {
    return readValue(this.meter.value);
  }

  protected readonly retry = () => this.meter.retry();

  protected save(change: DryerChange) {
    if (!this.dryer.error && this.dryer.value) {
      void this.change.run(this.runtime, dryerMutation(this.code), change, this.close);
    }
  }
}

export function fact(label: string, content: string | number | TemplateResult | readonly TemplateResult[]) {
  return html`<div class=${sessionFactClass}><small class=${sessionLabelClass}>${label}</small>${content}</div>`;
}

export function planFacts(session: Session) {
  const readings = measured(session.peak_watts, session.energy_kwh);
  return html`
    ${fact("Target", targetText(session))}
    ${session.peak_temperature_celsius !== null ? fact("Session peak temperature", peakText(session.peak_temperature_celsius)) : nothing}
    ${session.watts !== null ? fact("Power now", `${session.watts} W`) : nothing}
    ${readings ? fact("Measured power and energy", readings) : nothing}
    ${!readings && session.peak_temperature_celsius === null ? html`<p>No measurements reported.</p>` : nothing}
  `;
}

type Confirmation = {
  action: string;
  detail: string;
  change: SaveState;
  cancel: () => void;
  confirm: () => void;
  close: () => void;
  text: string;
  failed?: boolean;
};

export function confirmRemoval(
  host: HTMLElement,
  { action, detail, change, cancel, confirm, close, text, failed }: Confirmation,
) {
  return dryingDialog(host, {
    title: `${action}?`,
    detail,
    className: automaticClass,
    onClose: close,
    body: html`<p>${text}</p>
      ${failed ? banner("Session details may be out of date. Close and reopen to try again.", "out_of_date") : change.notice()}
      <div class=${sessionActionsClass}>
        <button type="button" class=${secondaryClass} ?disabled=${change.busy} @click=${cancel}>Cancel</button>
        <button type="button" class=${dangerClass} ?disabled=${Boolean(failed) || change.blocked}
          @click=${confirm}>${action}</button>
      </div>`,
  });
}
