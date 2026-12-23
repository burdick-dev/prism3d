import { html, nothing } from "lit";
import type { Project } from "../../screen/library";
import { projectAddress, projectLink } from "../../screen/navigation";
import {
  fileCount,
  projectDescription,
  projectKind,
  projectPlates,
  projectSource,
} from "../../screen/project-presentation";
import { projectCover } from "../../screen/ui";

type Cover = Parameters<typeof projectCover>[1];

export function savedProjects(matches: Project[], clear: () => void, cover: Cover) {
  const count = matches.length;
  return html`<div class="card projects-library-summary-card">
    <header class="projects-library-list-heading">
      <span role="status">${count} ${count === 1 ? "project" : "projects"}</span>
      ${count > 0 ? html`<span class="projects-library-saved-label">Saved files</span>` : nothing}
    </header>
    ${
      count
        ? html`<ul class="projects-library-list">${matches.map((project) => savedProject(project, cover))}</ul>`
        : html`<div class="projects-library-panel projects-library-panel-divider">
        <h3 class="projects-library-subtitle">No matching projects</h3>
        <p class="projects-library-description">Try a different search or clear the filter to see all saved projects.</p>
        <button type="button" class="secondary projects-library-button" @click=${clear}>Clear search</button>
      </div>`
    }
  </div>`;
}

function savedProject(project: Project, cover: Cover) {
  const source = projectSource(project.source_url);
  const description = projectDescription(project);
  return html`<li class="projects-library-record">
    ${projectCover(project, cover)}
    <div class="projects-library-summary">
      <h3 class="projects-library-subtitle">${projectLink(projectAddress(project.id), project.title, {
        className: "projects-library-link",
        page: cover.page,
      })}</h3>
      <p class="projects-library-row-note">${[source.name, project.creator].filter(Boolean).join(" · ")}</p>
      <p class="projects-library-file-meta">Initial file license: ${project.license || "Unknown"}</p>
      ${description ? html`<p class="projects-library-excerpt">${description}</p>` : nothing}
    </div>
    <div class="projects-library-file-facts">
      <p class="projects-library-row-note">${projectKind(project)}</p>
      <p class="projects-library-file-meta">${[
        fileCount(project.file_count),
        projectPlates(project.details?.plate_count),
      ]
        .filter(Boolean)
        .join(" · ")}</p>
    </div>
  </li>`;
}
