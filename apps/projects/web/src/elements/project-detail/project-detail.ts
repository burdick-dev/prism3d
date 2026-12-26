import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import { LibraryReadError, type Project } from "../../screen/library";
import {
  ADD_DESIGN,
  LIBRARY,
  projectLink,
  type ReturnPoint,
  restoreReturnFocus,
  signInHref,
  WORKSPACE,
} from "../../screen/navigation";
import { projectsIngress } from "../../screen/owner";
import { projectDescription, projectKind, projectSource } from "../../screen/project-presentation";
import { projectAsset } from "../../screen/ui";
import { detailCover } from "./cover";
import { initialCredit } from "./credit";
import { type DetailContext, DetailDialogs } from "./dialogs";
import { DetailFiles } from "./files";
import { Placement } from "./placement/placement";
import { Publication } from "./publication";
import { banner, detailId, focusId, readFeedback } from "./ui";
import { DetailVisit } from "./visit";
import "../../intake/file-actions.css";
import "./project-detail.css";

class ProjectDetail extends LitElement {
  static override properties = {
    projectId: { attribute: "project-id" },
    arrived: { type: Boolean },
    point: { attribute: false },
    runtime: { attribute: false },
  };

  declare projectId: string | undefined;
  declare arrived: boolean;
  declare point: ReturnPoint | undefined;
  declare runtime: BrowserRuntime | undefined;

  private readonly visit: DetailVisit = new DetailVisit(this);
  private readonly dialogs: DetailDialogs = new DetailDialogs(this);
  private readonly details: DetailFiles = new DetailFiles(this, this.visit, this.dialogs);
  private readonly publication: Publication = new Publication(this);
  private readonly placement = new Placement(this, this.visit);
  private readonly headingId = detailId("title");
  private readonly aboutId = detailId("about");
  private readonly failedCovers = new Set<string>();
  private access: "hidden" | "read" | "write" = "hidden";
  private focusHeading = false;
  private restored: ReturnPoint | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.ownerDocument.defaultView?.addEventListener("hashchange", this.details.hashChanged);
    this.ownerDocument.addEventListener("visibilitychange", this.publication.visibilityChanged);
  }

  override disconnectedCallback() {
    this.ownerDocument.defaultView?.removeEventListener("hashchange", this.details.hashChanged);
    this.ownerDocument.removeEventListener("visibilitychange", this.publication.visibilityChanged);
    this.visit.reset();
    this.reset();
    super.disconnectedCallback();
  }

  private reset() {
    this.access = "hidden";
    this.dialogs.reset();
    this.details.reset();
    this.publication.reset();
    this.placement.reset();
    this.failedCovers.clear();
    this.restored = undefined;
    this.focusHeading = this.arrived && !this.details.fragment;
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    if (this.visit.use(this.projectId ?? "", runtime)) this.reset();
    if (changed.has("arrived") && this.arrived && !this.details.fragment) this.focusHeading = true;
    this.syncAccess(runtime);
  }

  private syncAccess(runtime: BrowserRuntime) {
    const project = this.visit.record;
    if (!project) {
      if (this.access !== "hidden") this.reset();
      return;
    }
    if (this.access === "write" && !project.can_move) {
      this.placement.reset();
      this.dialogs.restrictWrites();
      this.details.restrictWrites();
    }
    this.access = project.can_move ? "write" : "read";
    this.publication.sync(project, runtime);
    this.details.sync(project);
  }

  protected override updated() {
    this.dialogs.updated();
    this.publication.updated();
    this.visit.poll();
    if (this.focusHeading && focusId(this, this.headingId)) this.focusHeading = false;
    if (this.visit.record && this.point?.trigger === ADD_DESIGN && this.restored !== this.point) {
      this.restored = this.point;
      restoreReturnFocus(this, this.point);
    }
    this.details.updated();
  }

  protected override render() {
    const { project, record } = this.visit;
    const value = project.value;
    if (value?.status === "signed-out" || this.projectError(401)) return this.signIn();
    if (this.projectError(403) || this.projectError(404)) return this.notFound();
    if (this.placement.active) return this.placement.render();
    return html`
      ${this.jumps(record)}
      ${!record && value?.status === "failed" ? this.heading("Project") : nothing}
      ${readFeedback(
        value,
        () => project.retry(),
        "Loading project…",
        "Could not load this project.",
        "Could not refresh this project. The details shown may be out of date.",
      )}
      ${record ? this.record(record) : nothing}`;
  }

  private notFound() {
    return html`
      ${this.heading("Project not found", this.backLink())}
      ${banner("project_not_found", "Project not found. It may no longer be available in your Library.")}`;
  }

  private projectError(status: number) {
    const value = this.visit.project.value;
    return value?.status === "failed" && value.error instanceof LibraryReadError && value.error.status === status;
  }

  private signIn() {
    return html`<section class="card">
      ${banner("signed_out", "Library requires sign-in. Sign in again to continue.")}
      ${projectsIngress(this.ownerDocument) ? nothing : html`<a class="projects-project-detail-action" href=${signInHref(this.ownerDocument)}>Sign in</a>`}
    </section>`;
  }

  private backLink() {
    return projectLink(LIBRARY, html`<span aria-hidden="true">←</span> Back to Library`, { page: this.ownerDocument });
  }

  private jumps(project: Project | undefined) {
    return html`<nav class="projects-project-detail-jumps" aria-label="Project sections">
      ${this.backLink()}
      ${project ? html`<a href="#files" class="link-chip">Browse files</a>` : nothing}
      ${project && projectDescription(project) ? html`<a href="#about" class="link-chip">About</a>` : nothing}
      ${project?.can_move ? this.placement.trigger() : nothing}
    </nav>`;
  }

  private heading(title: string, action: unknown = nothing, detail?: string) {
    return html`<header class="projects-project-detail-heading">
      <div><h2 class="projects-project-detail-title" id=${this.headingId} tabindex="-1">${title}</h2>
        ${detail ? html`<p>${detail}</p>` : nothing}</div>${action}</header>`;
  }

  private record(project: Project) {
    const context = this.context(project);
    if (!context) return nothing;
    const description = projectDescription(project);
    return html`
      <div class="projects-project-detail-hero">${this.cover(project)}
        <div class="projects-project-detail-attribution">
          ${this.attribution(project)}${this.storage(context)}
        </div>
      </div>
      ${this.details.render(context, this.publication.directory(project))}
      ${
        description
          ? html`<section id="about" tabindex="-1" class="projects-project-detail-about" aria-labelledby=${this.aboutId}>
        <h3 id=${this.aboutId} class="projects-project-detail-section-title">About this project</h3>
        <p class="projects-project-detail-description">${description}</p></section>`
          : nothing
      }
      ${this.dialogs.render(context)}`;
  }

  private context(project: Project): DetailContext | undefined {
    const { resource, runtime, files } = this.visit;
    if (!resource || !runtime) return undefined;
    return {
      project,
      resource,
      runtime,
      history: files.value,
      retry: () => files.retry(),
      asset: this.asset,
      cover: () => this.cover(project, true),
      save: (action) => this.details.metadata.save(project, action),
    };
  }

  private storage({ project, runtime }: DetailContext) {
    return html`<div class="projects-project-detail-chips"><span>Storage location</span><strong>${project.location_name}</strong>
      ${
        project.can_move
          ? html`<button type="button" class="projects-project-detail-chip" aria-haspopup="dialog"
        @click=${(event: Event) => this.dialogs.move(event, runtime)}>Move project</button>`
          : nothing
      }
      </div>${this.publication.render(project, runtime, this.visit.history?.models ?? [], this.asset, () => this.visit.recheckFiles())}`;
  }

  private readonly asset = (path: string) => projectAsset(this.ownerDocument, path, this.visit.runtime) ?? "";

  private cover(project: Project, thumbnail = false) {
    return detailCover(project, {
      asset: this.asset,
      thumbnail,
      failed: this.failedCovers,
      onError: (source) => {
        this.failedCovers.add(source);
        this.requestUpdate();
      },
    });
  }

  private attribution(project: Project) {
    const source = projectSource(project.source_url);
    const action = projectLink(`${WORKSPACE}?add=${encodeURIComponent(project.id)}`, "Add to My Designs", {
      className: "projects-project-detail-action",
      returnKey: ADD_DESIGN,
      page: this.ownerDocument,
    });
    return html`
      <div class="projects-project-detail-tags"><span class="projects-project-detail-tag">${source.name}</span>
        <span class="projects-project-detail-tag">${projectKind(project)}</span></div>
      ${this.heading(project.title, action, project.creator ? `by ${project.creator}` : undefined)}
      ${
        source.href
          ? html`<a class="external-link" href=${source.href} target="_blank" rel="noreferrer">
        View on ${source.name} <span aria-hidden="true">↗</span></a>`
          : nothing
      }
      ${initialCredit(project)}`;
  }
}

export const element = ProjectDetail;
