import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveControllerHost } from "lit";
import type { Library } from "../screen/library";
import { DevicePicker } from "./device-picker";
import { groupAttempt } from "./import-attempts";
import { InboxPicker } from "./inbox-picker";
import { IntakeTransfer } from "./intake-transfer";
import type { ListingResult } from "./listing";
import { entryLabel, type Review, removeEntry, reviewPlan } from "./review-plan";
import { LocationChoice, ProjectReview } from "./review-resources";
import { reviewRow, selectionSummary } from "./review-row";
import { saveActions, saveFeedback } from "./save-actions";
import { alert, field, intakeClass, intakeId, preventSubmit, select } from "./ui";

interface RenderOptions {
  readonly runtime: BrowserRuntime;
  readonly library: Library;
  readonly saved: (project: string) => void;
  readonly cancel: () => void;
  readonly listing?: ListingResult;
}

interface ReviewDraft {
  readonly review: Review;
  readonly scope: string | undefined;
  readonly location: string | undefined;
  readonly openCredits: readonly string[];
  readonly save: IntakeTransfer["draft"];
}

type Plan = ReturnType<typeof reviewPlan>;

export class GroupedIntake {
  readonly device: DevicePicker;
  readonly inbox: InboxPicker;
  readonly save: IntakeTransfer;
  readonly heading = intakeId("review-heading");
  private readonly project: ProjectReview;
  private readonly location: LocationChoice;
  private readonly openCredits = new Set<string>();
  private scope: string | undefined;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    this.device = new DevicePicker(host);
    this.inbox = new InboxPicker(host);
    this.project = new ProjectReview(host);
    this.location = new LocationChoice(host);
    this.save = new IntakeTransfer(host);
  }

  use(runtime?: BrowserRuntime, library?: Library) {
    const review = this.device.review;
    this.inbox.use(review ? undefined : runtime, library?.inboxes);
    this.project.use(runtime, review?.projectId);
    this.location.use(review && !review.projectId ? runtime : undefined);
  }

  begin(scope?: string) {
    this.scope ??= scope;
  }

  get draft(): ReviewDraft | undefined {
    const review = this.device.review;
    return review && this.save.error
      ? {
          review,
          scope: this.scope,
          save: this.save.draft,
          location: this.location.selection,
          openCredits: [...this.openCredits],
        }
      : undefined;
  }

  restore(draft: ReviewDraft) {
    this.scope = draft.scope;
    this.location.restore(draft.location);
    this.openCredits.clear();
    for (const id of draft.openCredits) this.openCredits.add(id);
    this.device.update(draft.review);
    this.save.restore(draft.save);
  }

  clear() {
    this.device.clear();
    this.inbox.reset();
    this.save.reset();
    this.location.reset();
    this.openCredits.clear();
    this.scope = undefined;
  }

  renderReview(review: Review, options: RenderOptions) {
    const changed = !this.scope || this.scope !== options.library.importScope;
    const disabled = changed || this.device.reading || Boolean(this.save.pinned);
    const plan = reviewPlan(review, this.location.destination?.id, this.project.current);
    const title = review.entries.length > 1 ? "Save files to Library" : "Save to Library";
    return html`<h2 id=${this.heading} class=${intakeClass("heading")} tabindex="-1">${title}</h2>
      <form class=${intakeClass("grid")} aria-label="Review import" novalidate @submit=${preventSubmit}>
        <fieldset class=${`card ${intakeClass("panel")}`} ?disabled=${disabled}>
          ${selectionSummary(review.entries)}
          ${projectChoice(review, options.library, this.device.update)}
          ${this.rows(review, plan)}
          ${plan.invalidPlacement ? alert("invalid_placement", "Choose only one update per file and check the selected revisions.") : nothing}
          ${this.save.pinned ? nothing : this.device.render(options.listing)}
        </fieldset>
        ${this.confirmation(review, options, plan, changed, disabled)}
      </form>`;
  }

  private confirmation(review: Review, options: RenderOptions, plan: Plan, changed: boolean, disabled: boolean) {
    const ready = Boolean(plan.plan) && !disabled;
    return html`<aside class=${`card ${intakeClass("panel")}`}>
      <p class=${intakeClass("label")}>Details</p><h3>Where files go</h3>
      ${this.destination(review, disabled)}
      ${plan.files.size ? html`<p>Saving uploads the selected files and any ZIP to the Projects server.</p>` : nothing}
      <p>Each new file has its own history. Credit and license details are optional.</p>
      ${changed ? alert("profile_changed", "Your profile changed. Return to Library and start a new review.") : nothing}
      ${saveFeedback(this.save, "Saving to Library…", () => this.refresh(review), review.projectId ? "Refresh project" : "Refresh locations")}
      ${saveActions(this.save, { ...options, changed, ready, submit: () => this.submit(options, plan, ready) })}
    </aside>`;
  }

  private submit(options: RenderOptions, { plan, files }: Plan, ready: boolean) {
    const scope = this.scope;
    if (!ready || !plan || !scope) return;
    const location = this.project.current?.project.location_name ?? this.location.destination?.name ?? "";
    this.save.start(options.runtime, () => groupAttempt(plan, files, scope, location), options.saved);
  }

  private refresh(review: Review) {
    if (review.projectId) this.project.refresh();
    else this.location.refresh();
    this.save.reset();
  }

  private destination(review: Review, disabled: boolean) {
    if (this.save.pinned) return html`<p>Save to <strong>${this.save.pinned.location}</strong></p>`;
    if (!review.projectId)
      return html`${this.location.render(disabled)}<p>Only you can access this new project in Library.</p>`;
    const current = this.project.current;
    return html`${current ? html`<p>Save to <strong>${current.project.location_name}</strong></p>` : nothing}
      <p>You can add files only to a private project.</p>`;
  }

  private rows(review: Review, plan: Plan) {
    const current = this.project.current;
    if (review.projectId && !current)
      return this.project.feedback("Checking project files…", "Could not load this project's files.");
    return review.entries.map((item) =>
      reviewRow({
        item,
        label: entryLabel(item, review.entries),
        initial: !review.projectId && item.id === review.initial,
        target: plan.targets.get(item.id) ?? { type: "project" },
        history: current?.history,
        invalid: plan.blocked.has(item.id),
        creditOpen: this.openCredits.has(item.id),
        toggleCredit: () => {
          if (this.openCredits.has(item.id)) this.openCredits.delete(item.id);
          else this.openCredits.add(item.id);
          this.host.requestUpdate();
        },
        change: (next) =>
          this.device.update({ ...review, entries: review.entries.map((row) => (row.id === next.id ? next : row)) }),
        remove: () => {
          const next = removeEntry(review, item);
          if (!next) {
            this.save.reset();
            this.location.reset();
          }
          const remaining = new Set(next?.entries.map(({ id }) => id));
          for (const id of this.openCredits) if (!remaining.has(id)) this.openCredits.delete(id);
          this.device.update(next);
        },
      }),
    );
  }
}

function projectChoice(review: Review, library: Library, update: (review: Review) => void) {
  const projects = library.projects.filter((item) => item.can_move);
  const options = [{ id: "", label: "New project" }, ...projects.map(({ id, title }) => ({ id, label: title }))];
  if (review.projectId && !projects.some(({ id }) => id === review.projectId)) {
    options.push({ id: review.projectId, label: "Selected project unavailable" });
  }
  return html`${
    projects.length || review.projectId
      ? select(
          "Project",
          review.projectId ?? "",
          (id) => {
            update({
              ...review,
              projectId: id || undefined,
              entries: review.entries.map((item) => ({ ...item, target: undefined })),
            });
          },
          options,
        )
      : nothing
  }
    ${review.projectId ? nothing : newProject(review, update)}`;
}

function newProject(review: Review, update: (review: Review) => void) {
  return html`${field("Project name", review.title, (title) => update({ ...review, title }), {
    max: 160,
    hint: "Optional. Leave blank to use the initial file’s title or name.",
  })}
  ${
    review.entries.length > 1
      ? select(
          "Initial file",
          review.initial,
          (initial) => update({ ...review, initial }),
          review.entries.map((item) => ({ id: item.id, label: entryLabel(item, review.entries) })),
        )
      : nothing
  }`;
}
