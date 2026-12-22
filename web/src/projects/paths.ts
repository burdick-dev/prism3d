// The shell links to the two destinations without loading the Projects app.
export const LIBRARY = "/library";
export const DISCOVER = `${LIBRARY}/discover`;
export const WORKSPACE = "/workspace";
export const UPLOADS = `${WORKSPACE}/uploads`;

export const inWorkspace = (path: string) => path === WORKSPACE || path.startsWith(`${WORKSPACE}/`);

/** Resolve saved bookmarks without replacing their history entry, query or fragment. */
export function projectPath(pathname: string) {
  const path = pathname.replace(/\/+$/, "");
  if (path === "/projects" || path === "/projects/discover") return DISCOVER;
  return path.replace(/^\/projects(?=\/(?:library|workspace)(?:\/|$))/, "");
}

export function projectDestination(next: string) {
  const path = projectPath(next.split(/[?#]/, 1)[0] ?? "");
  if (inWorkspace(path)) return "Workspace";
  if (path === LIBRARY || path.startsWith(`${LIBRARY}/`)) return "Library";
  return undefined;
}
