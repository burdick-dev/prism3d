import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { Shell } from "../shell";
import { PageHeader } from "../ui";
import { Discover } from "./discover";
import { ImportPage } from "./library/import-page";
import { LibraryPage } from "./library/library-page";
import { ProjectMissing } from "./library/parts";
import { ProjectDetail } from "./library/project-detail";
import { IMPORT_PROJECT, LIBRARY, projectId, useProjectsLocation } from "./location";
import { ProjectsSections } from "./sections";
import "./projects.css";

export function ProjectsApp() {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  const location = useProjectsLocation();
  const { path } = location;
  const inLibrary = path === LIBRARY || path.startsWith(`${LIBRARY}/`);
  return (
    <QueryClientProvider client={client}>
      <Shell current="Projects">
        <div className="projects">
          {inLibrary ? (
            <>
              <PageHeader title="Projects" />
              <ProjectsSections library />
              <LibraryRoute key={path} {...location} />
            </>
          ) : (
            <Discover />
          )}
        </div>
      </Shell>
    </QueryClientProvider>
  );
}

function LibraryRoute({ path, arrived: focus, importContext }: ReturnType<typeof useProjectsLocation>) {
  if (path === LIBRARY) return <LibraryPage focus={focus} />;
  if (path === IMPORT_PROJECT) return <ImportPage focus={focus} context={importContext} />;
  const id = projectId(path);
  return id ? <ProjectDetail id={id} focus={focus} /> : <ProjectMissing focus={focus} />;
}
