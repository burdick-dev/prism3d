import { Banner, Button, PageHeader } from "../ui";
import type { DesignQueue } from "./data/designs";
import type { Project } from "./data/library-api";
import { type Refresh, useDesigns } from "./data/use-designs";
import { useLibrary } from "./data/use-library";
import { DesignList } from "./designs/list";
import { useDesignNavigation } from "./designs/navigation";
import { DesignPage } from "./designs/page";
import { LibraryReadFeedback } from "./library/parts";
import { ProjectCover } from "./library/project-cover";
import { LIBRARY, projectAddress, type ReturnPoint, useReturnFocus, WORKSPACE } from "./location";
import { ProjectLink } from "./project-link";
import "./workspace.css";

export function Workspace({ point }: { point?: ReturnPoint }) {
  const { query, check, concealed, refresh } = useDesigns();
  if (!query.isSuccess) {
    return (
      <>
        <WorkspaceHeader />
        {query.isPending ? (
          <p role="status">Loading My Designs…</p>
        ) : (
          <section className="card project-panel">
            <Banner>Could not load My Designs.</Banner>
            <Button onClick={() => void query.refetch()}>Refresh My Designs</Button>
            <BrowseLibrary />
          </section>
        )}
      </>
    );
  }
  return (
    <div hidden={concealed}>
      <PersonalWork key={query.data.scope} queue={query.data} refresh={refresh} point={point} check={check} />
    </div>
  );
}

function PersonalWork({
  queue,
  refresh,
  point,
  check,
}: {
  queue: DesignQueue;
  refresh: Refresh;
  point?: ReturnPoint;
  check: number;
}) {
  const { screen, show, section } = useDesignNavigation();
  const list = screen.kind === "list";
  useReturnFocus(point, queue.items.length > 0);
  return (
    <div className="design-workspace" ref={section} tabIndex={-1}>
      {list ? (
        <>
          <WorkspaceHeader />
          <div className="workspace-panels">
            <DesignList items={queue.items} show={show} browse={<BrowseLibrary />} />
            {!queue.items.length && <LibrarySummary key={check} point={point} />}
          </div>
        </>
      ) : (
        <DesignPage key={screen.kind} screen={screen} show={show} queue={queue} refresh={refresh} />
      )}
    </div>
  );
}

function BrowseLibrary() {
  return (
    <ProjectLink className="project-chip" href={LIBRARY}>
      Browse Library
    </ProjectLink>
  );
}

function WorkspaceHeader() {
  return (
    <>
      <PageHeader title="Workspace" />
      <nav aria-label="Workspace" className="project-chips">
        <ProjectLink className="project-chip" href={WORKSPACE} aria-current="page">
          My Designs
        </ProjectLink>
      </nav>
    </>
  );
}

function LibrarySummary({ point }: { point?: ReturnPoint }) {
  const library = useLibrary();
  useReturnFocus(point, point?.trigger === LIBRARY || library.isFetchedAfterMount);
  return (
    <section className="card project-panel" aria-label="In your Library">
      <p className="project-label">In your Library</p>
      <LibraryReadFeedback query={library} loading="Loading Library…" failure="Could not load the Library." />
      {library.isSuccess && library.isFetchedAfterMount && <RecentProject projects={library.data.projects} />}
    </section>
  );
}

function RecentProject({ projects }: { projects: Project[] }) {
  const latest = projects[0];
  return (
    <>
      <h2>{projects.length === 1 ? "1 project" : `${projects.length} projects`}</h2>
      <p>Your list stays empty until you add something.</p>
      {latest && (
        <>
          <ProjectCover project={latest} thumbnail />
          <ProjectLink className="workspace-recent" href={projectAddress(latest.id)}>
            {latest.title}
            <span aria-hidden="true">›</span>
          </ProjectLink>
        </>
      )}
    </>
  );
}
