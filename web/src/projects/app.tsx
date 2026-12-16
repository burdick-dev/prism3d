import { Shell } from "../shell";
import { PageHeader } from "../ui";
import { Discover } from "./discover";
import { LIBRARY, ProjectsSections } from "./sections";
import "./projects.css";

export function ProjectsApp() {
  const library = window.location.pathname.replace(/\/$/, "") === LIBRARY;
  return (
    <Shell current="Projects">
      <div className="projects">
        <PageHeader title="Projects" />
        <ProjectsSections library={library} />
        {library ? (
          <section className="card project-panel">
            <h2>Library is not available yet</h2>
            <p>Use Discover to find model pages and open them on the original sites.</p>
          </section>
        ) : (
          <Discover />
        )}
      </div>
    </Shell>
  );
}
