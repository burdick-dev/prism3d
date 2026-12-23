import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { coverPath, type Project } from "./library";
import { DISCOVER, IMPORT_PROJECT, type ImportContext, LIBRARY, projectLink, UPLOADS, WORKSPACE } from "./navigation";
import { projectsOwner } from "./owner";
import { projectKind } from "./project-presentation";
import { discoveryPreview } from "./web-url";

export const banner = (content: unknown, code?: string) =>
  html`<p class="banner project-banner" role="alert" data-error=${code ?? nothing}>${content}</p>`;

export const pageHeader = (title: string, action: unknown = nothing) =>
  html`<header class="heading project-page-heading"><h1>${title}</h1>${action}</header>`;

export function librarySections(discover = false) {
  return html`<nav class="project-chips" aria-label="Library">
    ${projectLink(LIBRARY, "Projects", { className: "project-chip", current: !discover })}
    ${projectLink(DISCOVER, "Discover", { className: "project-chip", current: discover })}
  </nav>`;
}

export function workspaceHeader() {
  return html`${pageHeader("Workspace")}
    <nav aria-label="Workspace" class="project-chips">
      ${projectLink(WORKSPACE, "My Designs", { className: "project-chip", current: "page" })}
      ${projectLink(UPLOADS, "Print uploads", { className: "project-chip" })}
    </nav>`;
}

export function importLink(importContext?: ImportContext) {
  return projectLink(
    importContext ? `${IMPORT_PROJECT}?source=listing` : IMPORT_PROJECT,
    importContext ? "Import 3MF" : "Add to Library",
    { className: "project-open", importContext },
  );
}

export function projectAsset(page: Document, path: string, runtime = runtimeFor(page)) {
  const base = runtime.apiBase(projectsOwner.id);
  return base && `${base}${path}`;
}

type CoverOptions = {
  page: Document;
  runtime?: BrowserRuntime | undefined;
  thumbnail?: boolean;
  failed?: ReadonlySet<string>;
  onError?: (source: string) => void;
};

export function projectCover(project: Project, { page, runtime, thumbnail, failed, onError }: CoverOptions) {
  const embedded = project.details?.has_cover ? projectAsset(page, coverPath(project.id), runtime) : undefined;
  const sources = [embedded, discoveryPreview(project.discovery?.thumbnail_url)];
  const source = sources.find((url) => url && !failed?.has(url));
  return html`<div class="library-cover">
    ${
      source
        ? html`<img src=${source} alt=${`Cover for ${project.title}`} loading=${thumbnail ? "lazy" : nothing}
      decoding="async" referrerpolicy="no-referrer" @error=${() => onError?.(source)}>`
        : html`<span aria-hidden="true">${projectKind(project)}</span>`
    }
  </div>`;
}
