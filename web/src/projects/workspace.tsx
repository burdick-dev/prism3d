import { useEffect } from "react";
import { Banner, Button, PageHeader } from "../ui";
import type { DesignQueue } from "./data/designs";
import type { Project } from "./data/library-api";
import { type Refresh, useDesigns } from "./data/use-designs";
import { useLibrary } from "./data/use-library";
import { ReferenceVisit } from "./data/use-references";
import { DesignList } from "./designs/list";
import { type Show, useDesignNavigation } from "./designs/navigation";
import { DesignPage } from "./designs/page";
import { LibraryReadFeedback } from "./library/parts";
import { ProjectCover } from "./library/project-cover";
import {
  type Bookmark,
  LIBRARY,
  projectAddress,
  type ReturnPoint,
  UPLOADS,
  useReturnFocus,
  WORKSPACE,
} from "./location";
import { ProjectLink } from "./project-link";
import "./workspace.css";

export function Workspace({
  point,
  onScope,
  bookmark,
}: {
  point?: ReturnPoint | undefined;
  onScope: (scope: string) => void;
  bookmark?: Bookmark | undefined;
}) {
  const { query, check, concealed, refresh } = useDesigns();
  const scope = query.data?.scope;
  useEffect(() => {
    if (scope) onScope(scope);
  }, [scope, onScope]);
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
      <PersonalWork
        key={query.data.scope}
        bookmark={bookmark}
        queue={query.data}
        refresh={refresh}
        point={point}
        check={check}
        checking={query.isPlaceholderData}
      />
    </div>
  );
}

type WorkProps = {
  bookmark?: Bookmark | undefined;
  queue: DesignQueue;
  refresh: Refresh;
  point?: ReturnPoint | undefined;
  check: number;
};

function PersonalWork({ checking, ...props }: WorkProps & { checking: boolean }) {
  const { queue, refresh, point, check } = props;
  const { screen, show, section } = useDesignNavigation(queue.items, checking, point, props.bookmark);
  const list = screen.kind === "list";
  if (checking && screen.kind === "detail") return null;
  return (
    <div className="design-workspace" ref={section} tabIndex={-1}>
      {list ? (
        <List {...props} show={show} />
      ) : (
        <ReferenceVisit value={{ check, point }}>
          <DesignPage key={screen.kind} screen={screen} show={show} queue={queue} refresh={refresh} />
        </ReferenceVisit>
      )}
    </div>
  );
}

function List({ queue, show, point, check, refresh }: WorkProps & { show: Show }) {
  useReturnFocus(point, queue.items.length > 0);
  return (
    <>
      <WorkspaceHeader />
      <div className="workspace-panels">
        <DesignList items={queue.items} show={show} browse={<BrowseLibrary />} verify={() => void refresh(true)} />
        {!queue.items.length && <LibrarySummary key={check} point={point} />}
      </div>
    </>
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
        <ProjectLink className="project-chip" href={UPLOADS}>
          Print uploads
        </ProjectLink>
      </nav>
    </>
  );
}

function LibrarySummary({ point }: { point?: ReturnPoint | undefined }) {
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
