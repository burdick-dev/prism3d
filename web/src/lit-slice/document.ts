import { type ElementPublication, elementLoader } from "../../../shared/web/src/element-loader";
import type { BrowserRuntime, InstalledApi, Session } from "../../../shared/web/src/runtime";
import { appHref } from "../app-path";

type Publication = ElementPublication & { readonly owner: string };
type PlacementConfig = {
  readonly installed: readonly InstalledApi[];
  readonly elements: readonly Publication[];
};

const runtimeModule = "@prism3d/shared/runtime";
type LoadRuntime = () => Promise<typeof import("../../../shared/web/src/runtime")>;
type ImportElement = NonNullable<Parameters<typeof elementLoader>[0]>;
type ImportModules = { runtime: LoadRuntime; element?: ImportElement };
const nativeImports = {
  runtime: () => import(/* @vite-ignore */ runtimeModule),
} satisfies ImportModules;

let config: PlacementConfig | undefined;
let modules: ImportModules = nativeImports;
let runtime: Promise<BrowserRuntime> | undefined;
let loadedRuntime: BrowserRuntime | undefined;
let session: Session | null = null;

export function initializeLitSlice(imports: ImportModules = nativeImports) {
  const declarations = document.getElementById("prism3d-placements")?.textContent;
  config = declarations ? (JSON.parse(declarations) as PlacementConfig) : undefined;
  modules = imports;
}

export const installed = (owner: string) => config?.installed.some(({ id }) => id === owner) ?? false;

export function setLitSession(next: Session | null) {
  session = next;
  loadedRuntime?.setSession(next);
}

/** Runtime stays lazy on React-only routes. All Lit placements in this document share this instance. */
function start(declarations: PlacementConfig) {
  const place = elementLoader(modules.element);
  const { installed, elements } = declarations;
  const ingressPath = appHref("/").slice(0, -1);
  return modules.runtime().then(({ installRuntime }) => {
    const loaded = installRuntime(document, {
      installed,
      ingressPath,
      placeElement: (owner, tag) => {
        const publication = elements.find((entry) => entry.owner === owner && entry.tag === tag);
        if (!publication) return Promise.reject(new Error(`No publication for ${tag}`));
        return place(publication);
      },
    });
    loaded.setSession(session);
    loadedRuntime = loaded;
    return loaded;
  });
}

export async function placePublished(owner: string, tag: string) {
  if (!config) throw new Error("The document has no element publications");
  if (!config.elements.some((entry) => entry.owner === owner && entry.tag === tag)) {
    throw new Error(`No publication for ${tag}`);
  }
  runtime ??= start(config);
  return (await runtime).place(owner, tag);
}
