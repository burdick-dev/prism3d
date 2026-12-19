import { DISCOVER, LIBRARY } from "./location";
import { ProjectLink } from "./project-link";

export function LibrarySections({ discover = false }: { discover?: boolean }) {
  return (
    <nav className="project-chips" aria-label="Library">
      <ProjectLink className="project-chip" href={LIBRARY} aria-current={discover ? undefined : "page"}>
        Projects
      </ProjectLink>
      <ProjectLink className="project-chip" href={DISCOVER} aria-current={discover ? "page" : undefined}>
        Discover
      </ProjectLink>
    </nav>
  );
}
