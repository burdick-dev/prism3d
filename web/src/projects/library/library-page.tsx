import { useRef, useState } from "react";
import { Button } from "../../ui";
import type { Project } from "../data/library-api";
import { useLibrary } from "../data/use-library";
import { webUrl } from "../data/web-url";
import { DISCOVER, projectAddress } from "../location";
import { ProjectLink } from "../project-link";
import { ImportLink, LibraryError, LibraryHeading, NoObjectStorage } from "./parts";

export function LibraryPage({ focus }: { focus: boolean }) {
  const library = useLibrary();
  const canImport = library.data?.storage_configured;
  return (
    <>
      <LibraryHeading title="Library" focus={focus} action={canImport ? <ImportLink /> : null} />
      {library.isPending ? <p role="status">Loading Library…</p> : null}
      {library.isError ? (
        <LibraryError busy={library.isFetching} retry={() => void library.refetch()}>
          {library.data
            ? "Could not refresh the Library. Saved projects shown may be out of date."
            : "Could not load the Library."}
        </LibraryError>
      ) : null}
      {canImport === false ? <NoObjectStorage /> : null}
      {library.data ? <SavedProjects projects={library.data.projects} canImport={canImport === true} /> : null}
    </>
  );
}

function SavedProjects({ projects, canImport }: { projects: Project[]; canImport: boolean }) {
  const [query, setQuery] = useState("");
  const search = useRef<HTMLInputElement>(null);
  const needle = query.trim().toLowerCase();
  const matches = projects.filter(({ title, creator, license, source_url }) =>
    [title, creator, license, source_url].some((value) => value?.toLowerCase().includes(needle)),
  );
  if (!projects.length) {
    return (
      <section className="card project-panel">
        <h3 className="library-subtitle">No saved projects yet</h3>
        <p>
          {canImport
            ? "Import a 3MF file from your device to keep it in your Library."
            : "Once object storage is configured, you can import a 3MF file from your device."}
        </p>
        <ProjectLink className="project-chip" href={DISCOVER}>
          Go to Discover
        </ProjectLink>
      </section>
    );
  }
  return (
    <section className="project-results" aria-label="Saved projects">
      <div className="card project-panel library-search">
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
        <p role="status">
          {matches.length} {matches.length === 1 ? "project" : "projects"}
        </p>
      </div>
      {matches.length ? (
        <ul className="library-list">
          {matches.map((project) => (
            <SavedProject key={project.id} project={project} />
          ))}
        </ul>
      ) : (
        <div className="card project-panel">
          <h3 className="library-subtitle">No matching projects</h3>
          <p>Try a different search or clear the filter to see all saved projects.</p>
          <Button
            type="button"
            variant="secondary"
            onClick={() => {
              setQuery("");
              search.current?.focus();
            }}
          >
            Clear search
          </Button>
        </div>
      )}
    </section>
  );
}

function SavedProject({ project }: { project: Project }) {
  const source = webUrl(project.source_url);
  return (
    <li className="card project-panel library-record">
      <h3 className="library-subtitle">
        <ProjectLink href={projectAddress(project.id)}>{project.title}</ProjectLink>
      </h3>
      <p>{project.file_name}</p>
      <p>{[project.creator, project.license, source?.hostname].filter(Boolean).join(" · ")}</p>
    </li>
  );
}
