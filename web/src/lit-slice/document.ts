import { type ReleaseManifest, readReleaseManifest } from "../../../host/web/src/release-manifest";
import { elementLoader } from "../../../shared/web/src/element-loader";
import type { BrowserRuntime, Session } from "../../../shared/web/src/runtime";
import { appHref } from "../app-path";
import { releaseFetch } from "./transport";

const runtimeModule = "@prism3d/shared/runtime";
type LoadRuntime = () => Promise<typeof import("../../../shared/web/src/runtime")>;
type ImportElement = NonNullable<Parameters<typeof elementLoader>[0]>;
type ImportModules = { runtime: LoadRuntime; element?: ImportElement };
const nativeImports = {
  runtime: () => import(/* @vite-ignore */ runtimeModule),
} satisfies ImportModules;

let config: ReleaseManifest = { apps: [] };
let modules: ImportModules = nativeImports;
let runtime: Promise<BrowserRuntime> | undefined;
let loadedRuntime: BrowserRuntime | undefined;
let session: Session | null = null;

export function initializeLitSlice(imports: ImportModules = nativeImports) {
  config = readReleaseManifest(document);
  modules = imports;
}

export const installed = (owner: string) => config.apps.some(({ id }) => id === owner);

function publication({ apps }: ReleaseManifest, owner: string, tag: string) {
  return apps.find(({ id }) => id === owner)?.elements.find((element) => element.tag === tag);
}

export function setLitSession(next: Session | null) {
  session = next;
  loadedRuntime?.setSession(next);
}

/** Runtime stays lazy on React-only routes. All Lit placements in this document share this instance. */
function start(declarations: ReleaseManifest) {
  const place = elementLoader(modules.element);
  const ingressPath = appHref("/").slice(0, -1);
  return modules.runtime().then(({ installRuntime }) => {
    const loaded = installRuntime(document, {
      installed: [{ id: "host", apiBase: "/api/" }, ...declarations.apps],
      ingressPath,
      fetch: releaseFetch,
      placeElement: (owner, tag) => {
        const element = publication(declarations, owner, tag);
        if (!element) return Promise.reject(new Error(`No publication for ${tag}`));
        return place(element);
      },
    });
    loaded.setSession(session);
    loadedRuntime = loaded;
    return loaded;
  });
}

export async function placePublished(owner: string, tag: string) {
  if (!publication(config, owner, tag)) {
    throw new Error(`No publication for ${tag}`);
  }
  runtime ??= start(config);
  return (await runtime).place(owner, tag);
}
