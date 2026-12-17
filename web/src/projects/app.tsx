import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { Shell } from "../shell";
import { PageHeader } from "../ui";
import { useLibrary } from "./data/use-library";
import { Discover } from "./discover";
import { ImportPage } from "./library/import-page";
import { LibraryPage } from "./library/library-page";
import { ImportLink, ProjectMissing } from "./library/parts";
import { ProjectDetail } from "./library/project-detail";
import { IMPORT_PROJECT, LIBRARY, projectId, useProjectsLocation } from "./location";
import { ProjectsSections } from "./sections";
import "./projects.css";

export function ProjectsApp() {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  const { path, arrived } = useProjectsLocation();
  const inLibrary = path === LIBRARY || path.startsWith(`${LIBRARY}/`);
  return (
    <QueryClientProvider client={client}>
      <Shell current="Projects">
        <div className="projects">
          <PageHeader title="Projects" action={inLibrary ? undefined : <DiscoverImport />} />
          <ProjectsSections library={inLibrary} />
          {inLibrary ? <LibraryRoute key={path} path={path} focus={arrived} /> : <Discover />}
        </div>
      </Shell>
    </QueryClientProvider>
  );
}

function LibraryRoute({ path, focus }: { path: string; focus: boolean }) {
  if (path === LIBRARY) return <LibraryPage focus={focus} />;
  if (path === IMPORT_PROJECT) return <ImportPage focus={focus} />;
  const id = projectId(path);
  return id ? <ProjectDetail id={id} focus={focus} /> : <ProjectMissing focus={focus} />;
}

function DiscoverImport() {
  const { data } = useLibrary();
  return data?.storage_configured ? <ImportLink /> : null;
}
