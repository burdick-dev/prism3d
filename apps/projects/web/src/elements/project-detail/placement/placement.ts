import { ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { LIBRARY, projectLink } from "../../../screen/navigation";
import { banner, denied, detailId, focusId } from "../ui";
import type { DetailVisit } from "../visit";
import { type Action, type Assessment, type Choice, placementResource, type Status, submit } from "./api";
import { button, choices, type Page, reviewPage, statusPage } from "./views";
import "./placement.css";

type Step =
  | { kind: "closed" | "status" | "choose" }
  | { kind: "review"; assessment: Assessment; choice: Choice }
  | { kind: "withdraw"; operation: string }
  | { kind: "posting"; request: AbortController; action: Action["action"] }
  | { kind: "error"; reason: keyof typeof errors };

const errors = {
  changed: "The selection changed. Check status and review the current project before approving.",
  unconfirmed:
    "The reply was lost or the change could not be confirmed. Check the assignment and project receipt before deciding again.",
  failed: "Could not check placement. Try again when storage is available.",
  denied: "You no longer have access to this placement.",
};

export class Placement {
  private readonly status: ResourceController<Status>;
  private readonly heading = detailId("placement-title");
  private readonly opener = detailId("placement");
  private step: Step = { kind: "closed" };
  private lastState: string | undefined;

  constructor(
    private readonly host: LitElement,
    private readonly visit: DetailVisit,
  ) {
    this.status = new ResourceController(host);
    host.addController(this);
  }

  get active() {
    return this.step.kind !== "closed";
  }

  reset() {
    if (this.step.kind === "posting") this.step.request.abort();
    this.step = { kind: "closed" };
    this.status.use(undefined, undefined);
    this.lastState = undefined;
  }

  trigger() {
    return html`<button id=${this.opener} type="button" class="link-chip" @click=${this.check}>Placement</button>`;
  }

  private readonly close = () => {
    this.reset();
    this.visit.project.retry();
    this.host.requestUpdate();
    void this.host.updateComplete.then(() => focusId(this.host, this.opener));
  };

  private show(step: Step) {
    this.step = step;
    this.host.requestUpdate();
  }

  private readonly check = () => {
    const { record, runtime } = this.visit;
    if (!record || !runtime) return;
    this.show({ kind: "status" });
    this.status.use(runtime, placementResource(record.id, detailId("check")));
  };

  hostUpdated() {
    if (!this.active) return;
    const state = this.host.querySelector<HTMLElement>("[data-placement]")?.dataset["placement"];
    if (state !== this.lastState) focusId(this.host, this.heading);
    this.lastState = state;
  }

  private async send(action: Action) {
    const { record, runtime } = this.visit;
    if (!record || !runtime || this.step.kind === "posting") return;
    const request = new AbortController();
    this.show({ kind: "posting", request, action: action.action });
    const outcome = await submit(runtime, record.id, action, request.signal).catch(
      () => ({ kind: action.action === "preview" ? "failed" : "unconfirmed" }) as const,
    );
    if (request.signal.aborted) return;
    if (outcome.kind === "saved") this.check();
    else if (outcome.kind === "review") this.show(outcome);
    else this.show({ kind: "error", reason: outcome.kind });
  }

  private error(reason: keyof typeof errors): Page {
    return {
      state: reason,
      title: reason === "unconfirmed" ? "Reply not confirmed" : "Check placement",
      content: banner(reason, errors[reason]),
      actions:
        reason === "denied"
          ? projectLink(LIBRARY, "Back to Library", { page: this.host.ownerDocument })
          : html`${button("Check status", this.check)}${button("Back to project", this.close, true)}`,
    };
  }

  private page(): Page {
    const { step } = this;
    const value = this.status.value;
    if (denied(value)) return this.error("denied");
    if (step.kind === "error") return this.error(step.reason);
    if (value?.status === "failed") return this.error("failed");
    if (value?.status !== "ready" || step.kind === "posting") {
      const writing = step.kind === "posting" && step.action !== "preview";
      return {
        state: "pending",
        title: "Project placement",
        content: html`<p role="status">${writing ? "Saving placement…" : "Checking placement…"}</p>`,
        actions: writing ? nothing : button("Cancel", this.close, true),
      };
    }
    const data = value.data;
    if (step.kind === "withdraw")
      return {
        state: "withdraw",
        title: "Withdraw approval?",
        content: html`<p>Stop operation ${step.operation} and release its holds. This does not reverse a committed switch or delete files.</p>`,
        actions: html`${button("Confirm withdrawal", () => void this.send({ action: "withdraw", operation: step.operation }))}
        ${button("Cancel", this.check, true)}`,
      };
    if (step.kind === "review")
      return reviewPage(
        step.assessment,
        (review) => void this.send({ action: "approve", review, choice: step.choice }),
        this.check,
      );
    if (step.kind === "choose")
      return choices(
        data,
        (policy) =>
          void this.send({
            action: "preview",
            choice: {
              location_revision: data.location_revision,
              previous: data.assignment?.operation ?? null,
              policy_id: policy.id,
              policy_revision: policy.revision,
            },
          }),
        this.check,
      );
    return statusPage(data, {
      choose: () => this.show({ kind: "choose" }),
      withdraw: (operation) => this.show({ kind: "withdraw", operation }),
      close: this.close,
      check: this.check,
    });
  }

  render() {
    const { title, content, state, actions } = this.page();
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || state === "denied") return;
      if (this.step.kind === "posting" && this.step.action !== "preview") return;
      event.preventDefault();
      this.close();
    };
    return html`<section class="card projects-project-detail-placement" aria-labelledby=${this.heading}
        data-placement=${state} @keydown=${onKey}>
      <h2 id=${this.heading} class="projects-project-detail-placement-heading" tabindex="-1">${title}</h2>
      ${state === "denied" ? nothing : html`<p>${this.visit.record?.title}</p>`}
      ${content}
      <div class="projects-project-detail-placement-actions">${actions}</div>
    </section>`;
  }
}
