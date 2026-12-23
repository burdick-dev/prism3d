import type { BrowserRuntime, ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import type { Library } from "../screen/library";
import { LIBRARY, projectAddress, projectLink, UPLOADS, WORKSPACE } from "../screen/navigation";
import { projectCover } from "../screen/ui";
import { type Design, type DesignQueue, priorities, stages, statuses } from "./model";
import { type Actions, button, header, notice } from "./view";

export function workspaceHeader() {
  const className = "projects-my-designs-chip";
  return html`${header("Workspace")}
    <nav aria-label="Workspace" class="projects-my-designs-actions">
      ${projectLink(WORKSPACE, "My Designs", { className, current: "page" })}
      ${projectLink(UPLOADS, "Print uploads", { className })}
    </nav>`;
}

export function browseLibrary() {
  return projectLink(LIBRARY, "Browse Library", { className: "projects-my-designs-chip" });
}

interface ListView {
  readonly queue: DesignQueue;
  readonly actions: Actions;
  readonly library: ReadValue<Library> | undefined;
  readonly page: Document;
  readonly runtime: BrowserRuntime | undefined;
  readonly retry: () => void;
  readonly cover: {
    readonly failed: ReadonlySet<string>;
    readonly onError: (source: string) => void;
  };
}

export function designList(view: ListView) {
  const { queue, actions } = view;
  const empty = queue.items.length === 0;
  const start = html`<div class="projects-my-designs-actions">
    ${button("Add a design", () => actions.show({ kind: "choose" }), { id: actions.id("add-design") })}
    ${browseLibrary()}
  </div>`;
  return html`${workspaceHeader()}
    <div class="projects-my-designs-panels">
      ${
        empty
          ? html`<section class="projects-my-designs-panel">
        <p class="projects-my-designs-label">Only you · 0 active</p>
        <h2 class="projects-my-designs-heading">What would you like to make?</h2>
        <p class="projects-my-designs-copy">Start with a thought or keep a link for later. You don’t need a file yet.</p>${start}
      </section>${summary(view)}`
          : html`<section class="projects-my-designs-panel projects-my-designs-intro">
        <p class="projects-my-designs-label projects-my-designs-intro-copy">Only you</p>
        <h2 class="projects-my-designs-heading projects-my-designs-intro-copy">Your work</h2>
        <p class="projects-my-designs-copy projects-my-designs-intro-copy">Order items manually. Changing priority never moves them. Notes and progress are private.</p>${start}
      </section>${cards(queue.items, actions)}`
      }
    </div>`;
}

function cards(items: readonly Design[], actions: Actions) {
  const groups = (["active", "set_aside", "completed"] as const).map((status) =>
    items.filter((item) => item.status === status),
  );
  const reorder = (groups[0]?.length ?? 0) > 1;
  return html`<div class="projects-my-designs-list">${groups
    .flat()
    .map((item) => card(item, reorder && item.status === "active", actions))}</div>`;
}

function reference(target: Design["target"]) {
  if (!target) return nothing;
  if ("unavailable" in target) return html`<p class="projects-my-designs-copy">Reference unavailable</p>`;
  if (target.model_id) return html`<p class="projects-my-designs-copy">Library model</p>`;
  if (target.revision_id) return html`<p class="projects-my-designs-copy">Library revision</p>`;
  if (target.snapshot_id) return html`<p class="projects-my-designs-copy">Library snapshot</p>`;
  return html`<p class="projects-my-designs-copy">Library project</p>`;
}

function card({ id, details, target, status }: Design, reorder: boolean, actions: Actions) {
  const title = actions.id(`design-title-${id}`);
  const label = status === "active" && !(target && "unavailable" in target) ? "Resume" : "View details";
  return html`<article class="projects-my-designs-panel" aria-labelledby=${title}>
    <p class="projects-my-designs-label">My Designs · ${statuses[status]}</p>
    <h2 class="projects-my-designs-heading" id=${title}>${details.title}</h2>
    ${reference(target)}
    <div class="projects-my-designs-fact"><span class="projects-my-designs-label">Stage</span>${stages[details.stage]}</div>
    <div class="projects-my-designs-fact"><span class="projects-my-designs-label">Priority</span>${priorities[details.priority]}</div>
    ${details.notes ? html`<p class="projects-my-designs-copy projects-my-designs-excerpt">${details.notes}</p>` : nothing}
    <div class="projects-my-designs-actions">
      ${button(label, () => actions.show({ kind: "detail", id }, undefined, !!target), { id: actions.id(`open-${id}`) })}
      ${reorder ? button("Reorder", () => actions.show({ kind: "order", id }), { id: actions.id(`order-${id}`), tone: "secondary" }) : nothing}
    </div>
  </article>`;
}

function summary(view: ListView) {
  const { library, retry } = view;
  return html`<section class="projects-my-designs-panel" aria-label="In your Library">
    <p class="projects-my-designs-label">In your Library</p>
    ${
      library?.status === "failed"
        ? html`${notice("Could not load the Library.", "library-read")}
      ${button("Try again", retry, { tone: "secondary" })}`
        : nothing
    }
    ${library?.status === "ready" ? recent(library.data.projects, view) : nothing}
    ${!library || library.status === "loading" ? html`<p role="status">Loading Library…</p>` : nothing}
  </section>`;
}

function recent(projects: readonly Library["projects"][number][], { page, runtime, cover }: ListView) {
  const latest = projects[0];
  return html`<h2 class="projects-my-designs-heading">${projects.length === 1 ? "1 project" : `${projects.length} projects`}</h2>
    <p class="projects-my-designs-copy">Your list stays empty until you add something.</p>
    ${
      latest
        ? html`${projectCover(latest, {
            page,
            runtime,
            thumbnail: true,
            ...cover,
            frameClass: "projects-my-designs-cover",
            imageClass: "projects-my-designs-cover-image",
          })}
      ${projectLink(projectAddress(latest.id), html`${latest.title}<span aria-hidden="true">›</span>`, { className: "projects-my-designs-recent" })}`
        : nothing
    }`;
}
