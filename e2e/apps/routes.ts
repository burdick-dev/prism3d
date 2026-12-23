import type { PublishedApp } from "../../shared/web/src/manifest";

export function matchedRoute(routes: PublishedApp["routes"], pathname: string) {
  const segments = (pathname.replace(/\/$/, "") || "/").split("/");
  return routes.filter((route) => "element" in route).find(({ path }) => matchesPath(path, segments));
}

function matchesPath(path: string, segments: readonly string[]) {
  const pattern = path.split("/");
  return (
    pattern.length === segments.length &&
    pattern.every((part, index) => {
      const segment = segments[index];
      return part === segment || (Boolean(segment) && /^\{[a-z0-9_-]+\}$/.test(part));
    })
  );
}
