import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { helpHref } from "../../../../../shared/web/src/help/addresses";
import { settingsHelp } from "../../manifest.json";
import { coverPath, type Project } from "./library";
import { DISCOVER, IMPORT_PROJECT, type ImportContext, LIBRARY, projectLink } from "./navigation";
import { projectsOwner } from "./owner";
import { projectKind } from "./project-presentation";
import { discoveryPreview } from "./web-url";

export const banner = (content: unknown, code?: string, ownedClass = "project-banner") =>
  html`<p class=${`banner ${ownedClass}`} role="alert" data-error=${code ?? nothing}>${content}</p>`;

export function storageSetup(page: Document) {
  return html`Ask an Admin to check Settings → Library → Storage locations to enable imports.
    <a class="link-chip" href=${helpHref(settingsHelp["storage-locations"], undefined, page)}>Set up Library</a>`;
}

export const pageHeader = (title: string, action: unknown = nothing) =>
  html`<header class="heading project-page-heading"><h1>${title}</h1>${action}</header>`;

export function librarySections(discover = false, className = "project-chip") {
  return html`<nav class="project-chips" aria-label="Library">
    ${projectLink(LIBRARY, "Projects", { className, current: !discover })}
    ${projectLink(DISCOVER, "Discover", { className, current: discover })}
  </nav>`;
}

export function importLink(importContext?: ImportContext, className = "project-open") {
  return projectLink(
    importContext ? `${IMPORT_PROJECT}?source=listing` : IMPORT_PROJECT,
    importContext ? "Import 3MF" : "Add to Library",
    { className, importContext },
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
  frameClass?: string;
  imageClass?: string;
};

export function projectCover(
  project: Project,
  { page, runtime, thumbnail, failed, onError, frameClass = "library-cover", imageClass }: CoverOptions,
) {
  const embedded = project.details?.has_cover ? projectAsset(page, coverPath(project.id), runtime) : undefined;
  const sources = [embedded, discoveryPreview(project.discovery?.thumbnail_url)];
  const source = sources.find((url) => url && !failed?.has(url));
  return html`<div class=${frameClass}>
    ${
      source
        ? html`<img class=${imageClass ?? nothing} src=${source} alt=${`Cover for ${project.title}`} loading=${thumbnail ? "lazy" : nothing}
      decoding="async" referrerpolicy="no-referrer" @error=${() => onError?.(source)}>`
        : html`<span aria-hidden="true">${projectKind(project)}</span>`
    }
  </div>`;
}
