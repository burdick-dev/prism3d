import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Shell } from "../shell";
import { PageHeader } from "../ui";
import { Discover } from "./discover";
import { ImportPage } from "./library/import-page";
import { LibraryPage } from "./library/library-page";
import { ProjectMissing } from "./library/parts";
import { ProjectDetail } from "./library/project-detail";
import { IMPORT_PROJECT, LIBRARY, projectId, useProjectsLocation, WORKSPACE } from "./location";
import { LibrarySections } from "./sections";
import { Workspace } from "./workspace";
import "./projects.css";

export function ProjectsApp({ standalone = false }: { standalone?: boolean }) {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  const location = useProjectsLocation();
  const workspace = location.path === WORKSPACE;
  const destination = workspace ? "Workspace" : "Library";
  useEffect(() => {
    document.title = `${destination} · ${standalone ? "Projects" : "Prism3D"}`;
  }, [destination, standalone]);
  return (
    <QueryClientProvider client={client}>
      <Shell current={destination} standaloneProjects={standalone}>
        <div className="projects">
          {workspace ? <Workspace point={location.point} /> : <LibraryRoute {...location} />}
        </div>
      </Shell>
    </QueryClientProvider>
  );
}

function LibraryRoute(location: ReturnType<typeof useProjectsLocation>) {
  if (location.path === "/projects" || location.path === "/projects/discover") return <Discover />;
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
  return id ? <ProjectDetail key={id} id={id} focus={focus} /> : <ProjectMissing focus={focus} />;
}
