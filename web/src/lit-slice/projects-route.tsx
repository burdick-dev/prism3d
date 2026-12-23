import { ProjectsApp } from "../projects/app";
import { Shell } from "../shell";

/** The legacy Projects screen does not need a Host frame to run. */
export function ProjectsRoute({ standalone = false }: { standalone?: boolean }) {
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
