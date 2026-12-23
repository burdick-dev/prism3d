import type { ProjectFile, ProjectHistory } from "../../project-files/file-api";

type Kind = "model" | "revision" | "snapshot";
export type Fragment = { kind: Kind; id: string; anchor: string };

function fragmentKind(value: string | undefined): value is Kind {
  return value === "model" || value === "revision" || value === "snapshot";
}

export function projectFragment(page: Document): Fragment | undefined {
  const [, kind, encoded] = /^#(model|revision|snapshot)-(.+)$/.exec(page.location.hash) ?? [];
  if (!fragmentKind(kind) || !encoded) return;
  try {
    const id = decodeURIComponent(encoded);
    return { kind, id, anchor: `${kind}-${id}` };
  } catch {
    return undefined;
  }
}

export function fragmentHref(kind: Kind, id: string) {
  return `#${kind}-${encodeURIComponent(id)}`;
}

export function clearFragment(page: Document, ...kinds: Kind[]) {
  const fragment = projectFragment(page);
  const view = page.defaultView;
  if (!view || !fragment || !kinds.includes(fragment.kind)) return;
  view.history.replaceState(view.history.state, "", page.location.pathname + page.location.search);
  view.dispatchEvent(new Event("hashchange"));
}

export function showRevision(page: Document, id: string) {
  const hash = fragmentHref("revision", id);
  if (page.location.hash === hash) page.defaultView?.dispatchEvent(new Event("hashchange"));
  else page.location.hash = hash;
}

export function revisionFile(files: readonly ProjectFile[], id: string) {
  return files.find((file) => file.revisions.some((revision) => revision.id === id));
}

export function fragmentAvailable(fragment: Fragment, history: ProjectHistory | undefined) {
  if (fragment.kind === "model") return history?.models?.some(({ id }) => id === fragment.id) ?? false;
  if (fragment.kind === "revision") return !!history && !!revisionFile(history.files, fragment.id);
  return Number.isSafeInteger(history?.generation);
}
