import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { type Choice, choices } from "../data/assignment";
import type { Visit } from "../data/automatic-drying";
import { dayAndTime, span } from "../data/drying";
import type { Places } from "../data/places";
import { readValue } from "../data/query";
import { type Draft, problemText, type TimeProblem, visitError, whole } from "../data/session-times";
import { banner } from "../ui";
import { automaticClass, sessionActionsClass, sessionFactClass, sessionLabelClass } from "./automatic-ui";
import { dryingDialog } from "./dialog";
import { DryingElement } from "./editor";
import { choiceLabel } from "./spool-search";
import { placesResource } from "./stock";
import { formClass, linkClass, primaryClass, secondaryClass } from "./styles";
import { sessionTime } from "./timing";

type Selection = { index: number; visit: Visit };
type Step = { mode: "list" | "search" } | { mode: "interval"; selection: Selection };

function visitSummary(visit: Visit, draft: Draft) {
  const part = whole(visit, draft) ? "Whole session" : "Part of the session";
  const times = visit.ended_at && visit.started_at ? span(visit.started_at, visit.ended_at) : "Finish unknown";
  return `${part} · ${times} ›`;
}

class EditInterval extends DryingElement {
  static override properties = {
    label: { type: String },
    draft: { attribute: false },
    selection: { attribute: false },
    onClose: { attribute: false },
    onDone: { attribute: false },
  };

  declare label: string;
  declare draft: Draft;
  declare selection: Selection;
  declare onClose: () => void;
  declare onDone: (spools: Visit[]) => void;
  private visit: Visit | null = null;
  private error: TimeProblem | undefined;

  protected override willUpdate(changed: PropertyValues<this>) {
    if (changed.has("selection")) this.visit = this.selection.visit;
  }

  private submit(event: SubmitEvent) {
    event.preventDefault();
    if (!this.visit) return;
    const index = this.selection.index;
    this.error = visitError(this.draft, this.visit, index);
    if (this.error) return this.requestUpdate();
    const spools = [...this.draft.spools];
    spools[index] = this.visit;
    this.onDone(spools);
  }

  private updateVisit(key: "started_at" | "ended_at", value: string) {
    if (this.visit) this.visit = { ...this.visit, [key]: value };
    this.requestUpdate();
  }

  protected override render() {
    const { draft, visit } = this;
    if (!visit) return nothing;
    return dryingDialog(this, {
      title: this.label,
      detail: "Time in the dryer during this session",
      className: automaticClass,
      onClose: this.onClose,
      body: html`<form class=${formClass} @submit=${(event: SubmitEvent) => this.submit(event)} novalidate>
        ${sessionTime("In from", visit.started_at, (value) => this.updateVisit("started_at", value))}
        ${sessionTime("Out at", visit.ended_at, (value) => this.updateVisit("ended_at", value))}
        ${
          draft.started_at && draft.ended_at
            ? html`
          <p>Must fall inside the session, ${dayAndTime(draft.started_at)} to ${dayAndTime(draft.ended_at)}.</p>`
            : nothing
        }
        ${this.error ? banner(problemText(this.error), this.error) : nothing}
        <div class=${sessionActionsClass}>
          <button type="button" class=${secondaryClass} @click=${this.onClose}>Cancel</button>
          <button type="submit" class=${primaryClass}>Save</button>
        </div>
        ${
          this.selection.index < draft.spools.length
            ? html`
          <button type="button" class=${linkClass}
            @click=${() => this.onDone(draft.spools.filter((_, index) => index !== this.selection.index))}>
            Remove from session
          </button>`
            : nothing
        }
      </form>`,
    });
  }
}

class Participation extends DryingElement {
  static override properties = {
    name: { type: String },
    draft: { attribute: false },
    disabled: { type: Boolean },
    onUpdate: { attribute: false },
  };

  declare name: string;
  declare draft: Draft;
  declare disabled: boolean;
  declare onUpdate: (spools: Visit[]) => void;
  private readonly places = new ResourceController<Places>(this);
  private step: Step = { mode: "list" };

  protected override firstUpdated() {
    this.places.use(this.runtime, placesResource);
  }

  private open(step: Step) {
    this.step = step;
    this.requestUpdate();
  }

  private choose({ chip }: Choice) {
    this.open({
      mode: "interval",
      selection: {
        index: this.draft.spools.length,
        visit: { code: chip.code, started_at: this.draft.started_at, ended_at: this.draft.ended_at },
      },
    });
  }

  private next(label: (code: string) => string) {
    if (this.step.mode === "search")
      return html`<filament-drying-spool-search
      .detail=${`Choose a spool that was in ${this.name}. Its time is set on the next step. The spool is not moved.`}
      .onChoose=${this.choose.bind(this)} .onClose=${() => this.open({ mode: "list" })}>
    </filament-drying-spool-search>`;
    if (this.step.mode === "interval") {
      const { selection } = this.step;
      return html`<filament-drying-interval .selection=${selection} .label=${label(selection.visit.code)}
        .draft=${this.draft} .onClose=${() => this.open({ mode: "list" })}
        .onDone=${(spools: Visit[]) => {
          this.onUpdate(spools);
          this.open({ mode: "list" });
        }}>
      </filament-drying-interval>`;
    }
    return nothing;
  }

  protected override render() {
    const { value, error } = readValue(this.places.value);
    const all = value ? choices(value, null, "") : [];
    const label = (code: string) => {
      const choice = all.find(({ chip }) => chip.code === code);
      return choice ? choiceLabel(choice) : code;
    };
    return html`
      ${error ? banner("Spools could not be read. Reopen to add a spool.", "unread_stock") : nothing}
      ${repeat(
        this.draft.spools,
        (visit) => `${visit.code}/${visit.started_at}`,
        (visit, index) => html`
        <button type="button" class=${sessionFactClass} ?disabled=${this.disabled}
          @click=${() => this.open({ mode: "interval", selection: { index, visit } })}>
          <small class=${sessionLabelClass}>${label(visit.code)}</small>${visitSummary(visit, this.draft)}
        </button>`,
      )}
      <button type="button" class=${secondaryClass} ?disabled=${!value || Boolean(error) || this.disabled}
        @click=${() => this.open({ mode: "search" })}>Add a spool</button>
      ${this.next(label)}`;
  }
}

if (!customElements.get("filament-drying-interval")) customElements.define("filament-drying-interval", EditInterval);
if (!customElements.get("filament-participation")) customElements.define("filament-participation", Participation);
