import { appPath } from "../app-path";
import { ProjectsApp } from "../projects/app";
import { LitSettings } from "../settings/lit-route";
import { Shell } from "../shell";

/** The legacy Projects screen does not need a Host frame to run. */
export function ProjectsRoute({ standalone = false }: { standalone?: boolean }) {
  if (standalone && appPath() === "/settings") {
    return (
      <Shell current="Settings" product="projects">
        <LitSettings projectsOnly />
      </Shell>
    );
  }
  return (
    <ProjectsApp
      standalone={standalone}
      frame={(current, content) => (
        <Shell current={current} product={standalone ? "projects" : "prism3d"}>
          {content}
        </Shell>
      )}
    />
  );
}
