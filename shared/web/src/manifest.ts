type Route = { readonly path: string; readonly element: string } | { readonly path: string; readonly legacy: true };

export interface Destination {
  readonly path: string;
  readonly label: string;
}

export interface PublishedElement {
  readonly tag: string;
  readonly module: string;
  readonly script: string;
  readonly stylesheet: string;
}

export interface AppManifest {
  readonly id: string;
  readonly routes: readonly Route[];
  readonly sidebar: readonly Destination[];
  readonly settingsSections: readonly string[];
  readonly elements: readonly { readonly tag: string }[];
  readonly uses: readonly string[];
  /** Help IDs of the app's pages, in the order Help and the site list them (ADR 0030). */
  readonly help?: readonly string[];
  /** Card bookmarks and individual settings name a published page or a headed section. */
  readonly settingsHelp?: Readonly<Record<string, string>>;
}

export interface PublishedApp extends AppManifest {
  readonly elements: readonly PublishedElement[];
}

type ManifestProblem =
  | { readonly code: "invalid-shape" }
  | { readonly code: "empty-declaration"; readonly id: string }
  | { readonly code: "duplicate"; readonly field: string; readonly value: string }
  | { readonly code: "unpublished-route-tag"; readonly path: string; readonly tag: string }
  | { readonly code: "bad-assets"; readonly id: string }
  | { readonly code: "bad-help-id"; readonly id: string; readonly page: string };

export class ManifestError extends Error {
  constructor(readonly problem: ManifestProblem) {
    super(`Invalid app manifest: ${JSON.stringify(problem)}`);
  }
}

const slug = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;

export function isAppId(value: string) {
  return slug.test(value);
}

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function text(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function path(value: unknown): value is string {
  return typeof value === "string" && /^\/(?:[a-z0-9_{}-]+(?:\/[a-z0-9_{}-]+)*)?$/.test(value);
}

function route(value: unknown): value is Route {
  if (!object(value)) return false;
  const { path: routePath, element, legacy } = value;
  return path(routePath) && (legacy === true ? element === undefined : legacy === undefined && text(element));
}

function destination(value: unknown): value is Destination {
  if (!object(value)) return false;
  const { path: routePath, label } = value;
  return path(routePath) && text(label);
}

function element(value: unknown): value is { readonly tag: string } {
  if (!object(value)) return false;
  const { tag } = value;
  return text(tag);
}

function list<T>(value: unknown, item: (value: unknown) => value is T): value is T[] {
  return Array.isArray(value) && value.every(item);
}

function helpDeclarations({ help = [], settingsHelp = {} }: Record<string, unknown>) {
  return (
    list(help, text) &&
    object(settingsHelp) &&
    Object.entries(settingsHelp).every(([name, target]) => slug.test(name) && text(target))
  );
}

function manifestShape(value: unknown): value is AppManifest {
  if (!object(value)) return false;
  const { id, routes, sidebar, settingsSections, elements, uses } = value;
  return (
    text(id) &&
    list(routes, route) &&
    list(sidebar, destination) &&
    list(settingsSections, text) &&
    list(elements, element) &&
    list(uses, text) &&
    helpDeclarations(value)
  );
}

export function elementJob(id: string, tag: string) {
  const job = tag.slice(id.length + 1);
  if (!tag.startsWith(`${id}-`) || !slug.test(job)) {
    throw new Error(`Element ${tag} must use the ${id}- prefix and a kebab-case job name`);
  }
  return job;
}

export function moduleName(id: string, tag: string) {
  return `@prism3d/${id}/${elementJob(id, tag)}`;
}

function unique(values: readonly string[], name: string) {
  const seen = new Set<string>();
  for (const value of values) {
    if (seen.has(value)) throw new ManifestError({ code: "duplicate", field: name, value });
    seen.add(value);
  }
  return seen;
}

function validateNavigation(routes: readonly Route[], sidebar: readonly Destination[], tags: ReadonlySet<string>) {
  const paths = unique(
    routes.map(({ path }) => path),
    "route",
  );
  unique(
    sidebar.map(({ path }) => path),
    "sidebar route",
  );
  for (const route of routes) {
    if ("element" in route && !tags.has(route.element)) {
      throw new ManifestError({ code: "unpublished-route-tag", path: route.path, tag: route.element });
    }
  }
  for (const entry of sidebar) {
    if (!paths.has(entry.path)) throw new Error(`Sidebar refers to undeclared route ${entry.path}`);
  }
}

function publishedTags({ id, elements, routes }: AppManifest) {
  if (elements.length === 0 && !routes.some((route) => "legacy" in route)) {
    throw new ManifestError({ code: "empty-declaration", id });
  }
  const tags = unique(
    elements.map(({ tag }) => tag),
    "element tag",
  );
  for (const tag of tags) elementJob(id, tag);
  return tags;
}

function validateHelp(id: string, help: readonly string[]) {
  unique(help, "help page");
  for (const page of help) {
    const name = page.slice(id.length + 1);
    if (!page.startsWith(`${id}.`) || !slug.test(name)) {
      throw new ManifestError({ code: "bad-help-id", id, page });
    }
  }
}

export function readAppManifest(value: unknown): AppManifest {
  if (!manifestShape(value)) throw new ManifestError({ code: "invalid-shape" });
  const { id, routes, sidebar, settingsSections, uses } = value;
  if (!isAppId(id)) throw new Error(`Invalid app ID: ${id}`);
  const tags = publishedTags(value);
  unique(settingsSections, "Settings section");
  unique(uses, "app dependency");
  validateHelp(id, value.help ?? []);
  validateNavigation(routes, sidebar, tags);
  for (const use of uses) {
    if (use === id || !isAppId(use)) throw new Error(`Invalid app dependency of ${id}: ${use}`);
  }
  return value;
}

function publishedElement(value: unknown): value is PublishedElement {
  if (!object(value)) return false;
  const { tag, module, script, stylesheet } = value;
  return (
    text(tag) &&
    text(module) &&
    typeof script === "string" &&
    /^elements\/[a-zA-Z0-9_-]+\.js$/.test(script) &&
    typeof stylesheet === "string" &&
    /^elements\/[a-zA-Z0-9_-]+\.css$/.test(stylesheet)
  );
}

export function readPublishedApp(value: unknown): PublishedApp {
  const manifest = readAppManifest(value);
  const { elements } = manifest;
  if (!elements.every(publishedElement)) throw new ManifestError({ code: "bad-assets", id: manifest.id });
  unique(
    elements.map(({ script }) => script),
    "element script",
  );
  unique(
    elements.map(({ stylesheet }) => stylesheet),
    "element stylesheet",
  );
  for (const element of elements) {
    if (element.module !== moduleName(manifest.id, element.tag)) {
      throw new Error(`Invalid published module name for ${element.tag}: ${element.module}`);
    }
  }
  return { ...manifest, elements };
}

interface InstalledApp {
  readonly manifest: PublishedApp;
  /** Directory URL, including the ingress prefix when applicable. */
  readonly base: string;
}

export function importsFor(apps: readonly InstalledApp[], shared: { readonly lit: string; readonly runtime: string }) {
  const manifests = apps.map(({ manifest }) => manifest);
  const publications = manifests.flatMap(({ elements }) => elements);
  unique(
    manifests.map(({ id }) => id),
    "app ID",
  );
  unique(
    manifests.flatMap(({ routes }) => routes.map(({ path }) => path)),
    "route",
  );
  unique(
    publications.map(({ tag }) => tag),
    "element tag",
  );
  const entries = apps.flatMap(({ manifest, base }) =>
    manifest.elements.map(({ module, script }) => [module, `${base}${script}`] as const),
  );
  const modules = [["lit", shared.lit], ["@prism3d/shared/runtime", shared.runtime], ...entries] as const;
  unique(
    modules.map(([name]) => name),
    "module",
  );
  return Object.fromEntries(modules);
}
