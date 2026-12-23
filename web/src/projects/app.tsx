import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { type ReactNode, useEffect, useState } from "react";
import { PageHeader } from "../ui";
import { Discover } from "./discover";
import { ImportPage } from "./library/import-page";
import { LibraryPage } from "./library/library-page";
import { ProjectMissing } from "./library/parts";
import { ProjectDetail } from "./library/project-detail";
import { DISCOVER, IMPORT_PROJECT, LIBRARY, projectId, UPLOADS, useProjectsLocation } from "./location";
import { inWorkspace } from "./paths";
import { LibrarySections } from "./sections";
import { PrintUploads } from "./uploads/page";
import { Workspace } from "./workspace";
import "./projects.css";

// A handoff must not revive a previously cached Library record before the
// service checks access. Keep caching within a destination, not across it.
function Visit({ children }: { children: ReactNode }) {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

export function ProjectsApp({
  standalone = false,
  frame = (_destination, content) => <main>{content}</main>,
}: {
  standalone?: boolean;
  frame?: (destination: "Library" | "Workspace", content: ReactNode) => ReactNode;
}) {
  const location = useProjectsLocation();
  const workspace = inWorkspace(location.path);
  const destination = workspace ? "Workspace" : "Library";
  useEffect(() => {
    document.title = `${destination} · ${standalone ? "Projects" : "Prism3D"}`;
  }, [destination, standalone]);
  return frame(
    destination,
    <Visit key={destination}>
      <div className="projects">{workspace ? <WorkspaceRoute {...location} /> : <LibraryRoute {...location} />}</div>
    </Visit>,
  );
}

function WorkspaceRoute({ path, arrived, point, importContext, onScope }: ReturnType<typeof useProjectsLocation>) {
  if (path === UPLOADS || path.startsWith(`${UPLOADS}/`)) {
    return <PrintUploads path={path} focus={arrived} point={point} onScope={onScope} />;
  }
  return <Workspace point={point} bookmark={importContext?.bookmark} onScope={onScope} />;
}

function LibraryRoute(location: ReturnType<typeof useProjectsLocation>) {
  if (location.path === DISCOVER) return <Discover />;
  return (
    <>
      <PageHeader title="Library" />
      <LibrarySections />
      <ProjectRoute {...location} />
    </>
  );
}

function ProjectRoute(location: ReturnType<typeof useProjectsLocation>) {
  const { path, arrived: focus, importContext, point, filter, setFilter } = location;
  if (path === LIBRARY) return <LibraryPage focus={focus} point={point} query={filter} setQuery={setFilter} />;
  if (path === IMPORT_PROJECT) return <ImportPage focus={focus} context={importContext} />;
  const id = projectId(path);
  return id ? <ProjectDetail key={id} id={id} focus={focus} point={point} /> : <ProjectMissing focus={focus} />;
}
