import type { RequestContext } from "@prism3d/shared/runtime";

export { projectsOwner } from "../settings/owner";

export class LibraryReadError extends Error {
  constructor(readonly status: number) {
    super(`Library request failed (${status})`);
  }
}

export async function readProjectJson<T>(context: RequestContext, path: string): Promise<T> {
  const response = await context.request(path);
  if (!response.ok) throw new LibraryReadError(response.status);
  return response.json();
}

export function json(method: string, body: unknown): RequestInit {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
}

/** As in the release frame, only the server's validated ingress document can supply a prefix. */
export function projectsIngress(page: Document) {
  const { filamentHost, ingressPath } = page.documentElement.dataset;
  return filamentHost === "home-assistant" ? (ingressPath ?? "") : "";
}

export function projectsHref(page: Document, path: string) {
  if (!path.startsWith("/") || path.startsWith("//")) return path;
  const prefix = projectsIngress(page);
  return prefix && !path.startsWith(`${prefix}/`) ? prefix + path : path;
}
