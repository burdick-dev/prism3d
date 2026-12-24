const reactPackages =
  /^(react|react-dom|@types\/react(-dom)?|@vitejs\/plugin-react(-swc)?|@testing-library\/react|@tanstack\/react-query)@/;

/** A lock entry names the resolved package even when an npm alias requests it. */
export function rejectReactPackages(source: string, path: string) {
  const lock = Bun.JSON5.parse(source) as { packages: Record<string, [string, ...unknown[]]> };
  const rejected = Object.values(lock.packages)
    .map(([resolution]) => resolution)
    .filter((resolution) => reactPackages.test(resolution));
  if (rejected.length) throw new Error(`${path}: React dependencies are not allowed: ${rejected.join(", ")}`);
}

if (import.meta.main) {
  const path = new URL("../../bun.lock", import.meta.url);
  rejectReactPackages(await Bun.file(path).text(), path.pathname);
}
