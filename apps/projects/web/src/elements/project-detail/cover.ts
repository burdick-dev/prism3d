import { html, nothing } from "lit";
import { coverPath, type Project } from "../../screen/library";
import { projectKind } from "../../screen/project-presentation";
import { discoveryPreview } from "../../screen/web-url";

type Cover = {
  asset: (path: string) => string;
  onError: (source: string) => void;
  failed: ReadonlySet<string>;
  thumbnail: boolean;
};

export function detailCover(project: Project, { asset, onError, failed, thumbnail }: Cover) {
  const embedded = project.details?.has_cover ? asset(coverPath(project.id)) : undefined;
  const fallback = discoveryPreview(project.discovery?.thumbnail_url);
  const source = [embedded, fallback].find((url) => url && !failed.has(url));
  return html`<div class="projects-project-detail-cover">
    ${
      source
        ? html`<img class="projects-project-detail-cover-image" src=${source} alt=${`Cover for ${project.title}`}
      loading=${thumbnail ? "lazy" : nothing} decoding="async" referrerpolicy="no-referrer" @error=${() => onError(source)}>`
        : html`<span aria-hidden="true">${projectKind(project)}</span>`
    }
  </div>`;
}
