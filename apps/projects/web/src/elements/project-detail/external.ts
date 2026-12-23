import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { applyExternal, externalError, type Review, type Scan, scanResource } from "../../project-files/external-api";
import type { ProjectModel } from "../../project-files/file-api";
import type { Project } from "../../screen/library";
import { ExternalDecisions } from "./external-row";
import { banner } from "./ui";

type Binding = { runtime: BrowserRuntime; project: Project; check: number; generation: number | undefined };
type ReviewFailure = ReturnType<typeof externalError>;
type ReviewState =
  | { kind: "ready" }
  | { kind: "applying" }
  | { kind: "checking"; after: number }
  | { kind: "failed"; failure: ReviewFailure };

export class ExternalChanges {
  private readonly reader: ResourceController<Scan | null>;
  private binding: Binding | undefined;
  private state: ReviewState = { kind: "ready" };
  private attempt = 0;
  private visit = 0;
  private pendingFollowUp = false;
  private startedVisible = false;
  private observed: Scan | null | undefined;
  private automatic = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly reviewed = new Map<string, string>();
  private readonly decisions: ExternalDecisions;

  constructor(private readonly host: LitElement) {
    this.reader = new ResourceController(host);
    this.decisions = new ExternalDecisions(() => host.requestUpdate());
  }

  reset() {
    ++this.visit;
    this.binding = undefined;
    this.reader.use(undefined, undefined);
    this.state = { kind: "ready" };
    this.observed = undefined;
    this.automatic = false;
    this.pendingFollowUp = false;
    this.reviewed.clear();
    this.decisions.reset();
    this.stopTimer();
  }

  sync(next: Binding | undefined) {
    if (!next) {
      if (this.binding) this.reset();
      return;
    }
    if (this.binding?.check === next.check) return;
    this.binding = next;
    if (this.state.kind === "failed" || this.state.kind === "applying") return;
    if (this.state.kind === "checking" && next.check <= this.state.after) return;
    this.state = { kind: "ready" };
    this.begin();
  }

  visibilityChanged() {
    if (this.host.ownerDocument.hidden) {
      this.startedVisible = false;
      this.stopTimer();
      return;
    }
    const value = this.reader.value;
    if (
      this.state.kind === "ready" &&
      value?.status !== "failed" &&
      (value?.status === "loading" || this.current()?.capture)
    ) {
      this.begin();
      this.host.requestUpdate();
    }
  }

  private begin() {
    const current = this.binding;
    if (!current || (this.reader.value?.status === "ready" && this.reader.value.data === null)) return;
    this.stopTimer();
    this.decisions.clearBranches();
    this.observed = undefined;
    this.startedVisible = !this.host.ownerDocument.hidden;
    this.reader.use(current.runtime, scanResource(current.project, current.check, ++this.attempt));
  }

  private current() {
    const value = this.reader.value;
    const { generation } = this.binding ?? {};
    if (value?.status !== "ready" || !value.data) return;
    if (generation === undefined || value.data.generation === generation) return value.data;
    return undefined;
  }

  updated() {
    const scan = this.current();
    if (!scan || scan === this.observed || this.state.kind !== "ready" || this.host.ownerDocument.hidden) return;
    if (!this.startedVisible && scan.capture) {
      this.begin();
      this.host.requestUpdate();
      return;
    }
    this.observed = scan;
    this.automatic = !!scan.capture;
    this.schedule(scan);
    this.capture(scan);
  }

  private capture(scan: Scan) {
    const capture = scan.capture;
    if (capture)
      scan.changes.some(
        (change) => capture.paths.includes(change.path) && this.save({ change, automatic: capture.revision }),
      );
  }

  private schedule(scan: Scan) {
    if (!this.pendingFollowUp && scan.changes.some(({ kind }) => kind === "pending")) {
      this.timer = setTimeout(() => {
        this.pendingFollowUp = true;
        this.begin();
        this.host.requestUpdate();
      }, 3000);
    } else if (scan.capture) {
      this.timer = setTimeout(() => {
        this.begin();
        this.host.requestUpdate();
      }, 60_000);
    }
  }

  private stopTimer() {
    clearTimeout(this.timer);
    this.timer = undefined;
  }

  private remember(scan: Scan, review: Review) {
    if (!scan.capture || review.change.kind !== "modified") return true;
    const { path, revision_id, sha256 } = review.change;
    const observation = `${scan.capture.revision}:${revision_id}:${sha256}`;
    const previous = this.reviewed.get(path);
    this.reviewed.set(path, observation);
    return !review.automatic || previous !== observation;
  }

  private save(review: Review) {
    const scan = this.current();
    const current = this.binding;
    if (
      !scan ||
      !current ||
      this.state.kind !== "ready" ||
      !scan.changes.includes(review.change) ||
      !this.remember(scan, review)
    )
      return false;
    this.stopTimer();
    this.state = { kind: "applying" };
    this.host.requestUpdate();
    void this.apply(current, scan, review, this.visit);
    return true;
  }

  private async apply(current: Binding, scan: Scan, review: Review, visit: number) {
    try {
      await current.runtime.mutate(applyExternal(current.project), { scan, review });
      if (this.visit !== visit) return;
      this.awaitPublication(current.check);
    } catch (error) {
      if (this.visit !== visit) return;
      this.state = { kind: "failed", failure: externalError(error, "Could not confirm the save. Scan again.") };
    }
    this.host.requestUpdate();
  }

  private awaitPublication(after: number) {
    if (this.binding && this.binding.check > after) {
      this.state = { kind: "ready" };
      this.begin();
    } else this.state = { kind: "checking", after };
  }

  private rescan(recheck: () => void) {
    this.pendingFollowUp = false;
    if (this.state.kind === "failed" && this.binding) {
      const { check } = this.binding;
      this.state = { kind: "checking", after: check };
      recheck();
    } else this.begin();
    this.host.requestUpdate();
  }

  render(models: ProjectModel[], recheck: () => void) {
    const value = this.reader.value;
    if (!this.binding || (value?.status === "ready" && value.data === null)) return nothing;
    const busy = this.state.kind === "applying" || this.state.kind === "checking";
    const scan = this.current();
    return html`<section class="projects-project-detail-external" aria-label="External changes">
      <header class="projects-project-detail-heading">
        <h3 class="projects-project-detail-subtitle">External changes</h3>
        <button type="button" class="projects-project-detail-chip" ?disabled=${busy || value?.status === "loading"}
          @click=${() => this.rescan(recheck)}>Scan again</button>
      </header>
      ${this.captureStatus(scan)}
      ${this.review(value?.status === "failed" ? externalError(value.error, "Could not check for external changes. Scan again.") : undefined, scan, models)}
    </section>`;
  }

  private captureStatus(scan: Scan | undefined) {
    const value = this.reader.value;
    const automatic = scan ? !!scan.capture : this.automatic;
    if (!automatic) return nothing;
    const paused = this.state.kind === "failed" || value?.status === "failed";
    return html`<p class="projects-project-detail-meta">${
      paused
        ? "Automatic capture is paused. Choose Scan again to resume."
        : "Automatic capture is on for selected file kinds. Projects checks every minute while this page is visible."
    }</p>`;
  }

  private review(failure: ReviewFailure | undefined, scan: Scan | undefined, models: ProjectModel[]) {
    const { state } = this;
    if (state.kind === "failed") return banner(state.failure.code, state.failure.message);
    if (state.kind === "checking") return html`<p role="status">Checking project history and publication…</p>`;
    if (failure) return banner(failure.code, failure.message);
    if (!scan) return html`<p role="status">Scanning working copies…</p>`;
    const busy = state.kind === "applying";
    const status = busy
      ? "Applying change…"
      : scan.changes.length
        ? "Review the changes below before saving them manually."
        : "No external changes.";
    return html`<p role="status" class="projects-project-detail-meta">${status}</p>
      ${scan.changes.map((change) => this.decisions.render(change, busy, models, (review) => this.save(review)))}`;
  }
}
