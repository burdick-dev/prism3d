export const LIBRARY = "/projects/library";
const DISCOVER = "/projects/";

export function ProjectsSections({ library }: { library: boolean }) {
  return (
    <nav className="project-chips" aria-label="Projects">
      <a className="project-chip" href={LIBRARY} aria-current={library ? "page" : undefined}>
        Library
      </a>
      <a className="project-chip" href={DISCOVER} aria-current={library ? undefined : "page"}>
        Discover
      </a>
    </nav>
  );
}
