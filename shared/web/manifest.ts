export interface PublishedElement {
  readonly tag: string;
  readonly module: string;
  readonly script: string;
  readonly stylesheet: string;
}

export interface AppManifest {
  readonly id: string;
  readonly routes: readonly { readonly path: string; readonly element: string }[];
  readonly sidebar: readonly { readonly label: string; readonly path: string }[];
  readonly settingsSections: readonly string[];
  readonly elements: readonly PublishedElement[];
  readonly uses: readonly string[];
}

export function checkManifest(manifest: AppManifest) {
  const seen = new Set<string>();
  for (const { tag } of manifest.elements) {
    const suffix = tag.slice(manifest.id.length + 1);
    if (!tag.startsWith(`${manifest.id}-`) || !/^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/.test(suffix)) {
      throw new Error(`Element ${tag} must use the ${manifest.id}- prefix and a kebab-case job name`);
    }
    if (seen.has(tag)) throw new Error(`Duplicate element tag: ${tag}`);
    seen.add(tag);
  }
}
