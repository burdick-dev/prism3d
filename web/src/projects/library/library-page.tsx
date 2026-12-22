import { useRef } from "react";
import { Button } from "../../ui";
import { type Library, needsSignIn, type Project } from "../data/library-api";
import { fileCount, projectDescription, projectKind, projectPlates, projectSource } from "../data/project-presentation";
import { useLibrary } from "../data/use-library";
import { DISCOVER, projectAddress, type ReturnPoint, useReturnFocus } from "../location";
import { ProjectLink } from "../project-link";
import { ImportLink, LibraryHeading, LibraryReadFeedback, LibrarySignIn, NoStorageLocation } from "./parts";
import { ProjectCover } from "./project-cover";

type Filter = { query: string; setQuery: (query: string) => void };

export function LibraryPage({ focus, point, ...filter }: Filter & { focus: boolean; point?: ReturnPoint | undefined }) {
  const library = useLibrary();
  const data = library.data;
  useReturnFocus(point, library.isSuccess);
  if (needsSignIn(library.error)) return <LibrarySignIn />;
  return (
    <>
      <LibraryHeading
        title="Projects"
        detail="Browse the projects you’ve saved."
        focus={focus}
        action={data?.storage_configured && <ImportLink />}
      />
      <LibraryReadFeedback
        query={library}
        loading="Loading Library…"
        failure="Could not load the Library."
        stale="Could not refresh the Library. Saved projects shown may be out of date."
      />
      {data && <LibraryContents library={data} {...filter} />}
    </>
  );
}

function LibraryContents({ library, ...filter }: Filter & { library: Library }) {
  return (
    <>
      {library.storage_configured === false && <NoStorageLocation />}
      <SavedProjects projects={library.projects} canImport={library.storage_configured} {...filter} />
    </>
  );
}

function SavedProjects({ projects, canImport, query, setQuery }: Filter & { projects: Project[]; canImport: boolean }) {
  const search = useRef<HTMLInputElement>(null);
  const needle = query.trim().toLowerCase();
  const matches = projects.filter(({ title, creator, license, source_url }) =>
    [title, creator, license, source_url].some((value) => value?.toLowerCase().includes(needle)),
  );
  function clearSearch() {
    setQuery("");
    search.current?.focus();
  }

  if (!projects.length) return <EmptyLibrary canImport={canImport} />;
  return (
    <section className="project-results" aria-label="Saved projects">
      <div className="library-search">
        <label>
          Search projects
          <input
            ref={search}
            type="search"
            placeholder="Title, creator, license or source"
            value={query}
            onChange={(event) => setQuery(event.currentTarget.value)}
          />
        </label>
      </div>
      <SavedProjectResults matches={matches} clearSearch={clearSearch} />
    </section>
  );
}

function SavedProjectResults({ matches, clearSearch }: { matches: Project[]; clearSearch: () => void }) {
  const count = matches.length;
  return (
    <div className="card library-results">
      <header className="library-list-heading project-label">
        <span role="status">
          {count} {count === 1 ? "project" : "projects"}
        </span>
        {count > 0 && <span>Saved files</span>}
      </header>
      {count > 0 ? (
        <ul className="library-list">
          {matches.map((project) => (
            <SavedProject key={project.id} project={project} />
          ))}
        </ul>
      ) : (
        <div className="project-panel">
          <h3 className="library-subtitle">No matching projects</h3>
          <p>Try a different search or clear the filter to see all saved projects.</p>
          <Button type="button" variant="secondary" onClick={clearSearch}>
            Clear search
          </Button>
        </div>
      )}
    </div>
  );
}

function EmptyLibrary({ canImport }: { canImport: boolean }) {
  return (
    <section className="card project-panel">
      <h3 className="library-subtitle">No saved projects yet</h3>
      <p>
        {canImport
          ? "Add a design, its CAD and mesh files, or a print profile."
          : "Once a storage location is configured, you can add files from your device."}
      </p>
      <ProjectLink className="project-chip" href={DISCOVER} returnKey="empty-discover">
        Go to Discover
      </ProjectLink>
    </section>
  );
}

function SavedProject({ project }: { project: Project }) {
  const source = projectSource(project.source_url);
  const description = projectDescription(project);
  return (
    <li className="library-record">
      <ProjectCover project={project} thumbnail />
      <div className="library-summary">
        <h3 className="library-subtitle">
          <ProjectLink className="library-text-link" href={projectAddress(project.id)}>
            {project.title}
          </ProjectLink>
        </h3>
        <p>{[source.name, project.creator].filter(Boolean).join(" · ")}</p>
        <p className="library-file-meta">Initial file license: {project.license || "Unknown"}</p>
        {description ? <p className="library-excerpt">{description}</p> : null}
      </div>
      <div className="library-file-facts">
        <p>{projectKind(project)}</p>
        <p className="library-file-meta">
          {[fileCount(project.file_count), projectPlates(project.details?.plate_count)].filter(Boolean).join(" · ")}
        </p>
      </div>
    </li>
  );
}
