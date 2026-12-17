import { DISCOVER, LIBRARY } from "./location";
import { ProjectLink } from "./project-link";

export function ProjectsSections({ library }: { library: boolean }) {
  return (
    <nav className="project-chips" aria-label="Projects">
      <ProjectLink className="project-chip" href={LIBRARY} aria-current={library ? "page" : undefined}>
        Library
      </ProjectLink>
      <ProjectLink className="project-chip" href={DISCOVER} aria-current={library ? undefined : "page"}>
        Discover
      </ProjectLink>
    </nav>
  );
}
