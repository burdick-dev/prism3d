import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { LibraryReadError, type Project, projectApi } from "../screen/library";
import { projectsOwner } from "../screen/owner";
import { saveTimeoutMs } from "../screen/upload";
import { count, directoryKey, listOf, object, optional, text } from "./file-api";

export type Directory = {
  directory: string;
  location_id: string;
  location_revision?: string;
  generation?: number;
  files?: { id: string; revision_id: string; path: string }[];
  ready: boolean;
  published: boolean;
};

export function readyForReview(data: Directory | null | undefined, locationId: string) {
  return !!data && data.location_id === locationId && data.ready && data.published;
}

export function relativePath(path: unknown): path is string {
  if (!text(path) || path.startsWith("~") || /[:\\\p{Cc}\p{Bidi_Control}]/u.test(path)) return false;
  return path.split("/").every((part) => !["", ".", ".."].includes(part));
}

function publishedFile(value: unknown) {
  return object(value) && text(value["id"]) && text(value["revision_id"]) && relativePath(value["path"]);
}

function validDirectory(value: unknown): value is Directory {
  return (
    object(value) &&
    text(value["location_id"]) &&
    relativePath(value["directory"]) &&
    typeof value["ready"] === "boolean" &&
    typeof value["published"] === "boolean" &&
    optional(value["location_revision"], text) &&
    optional(value["generation"], count) &&
    optional(value["files"], (files) => listOf(files, publishedFile))
  );
}

export type DirectoryReading = { directory: Directory | null; check: number };
let checks = 0;

async function load(context: RequestContext, project: Project, method?: "POST"): Promise<DirectoryReading> {
  const check = ++checks;
  const response = await context.request(
    `${projectApi(project.id)}/working-directory`,
    method
      ? {
          method,
          headers: { "Content-Type": "application/json" },
          body: "{}",
          redirect: "error",
          signal: AbortSignal.timeout(saveTimeoutMs),
        }
      : undefined,
  );
  if (response.status === 404 && !method) return { directory: null, check };
  if (!response.ok) throw new LibraryReadError(response.status);
  const reply: unknown = await response.json();
  if (!validDirectory(reply)) throw new Error("Invalid working directory status.");
  return { directory: reply, check };
}

export function directoryResource(project: Project): Resource<DirectoryReading> {
  return {
    owner: projectsOwner,
    key: [...directoryKey(project.id), project.location_id, project.location_revision],
    staleTime: 0,
    read: (context) => load(context, project),
  };
}

export function publicationCheck() {
  return checks;
}

export function publishDirectory(project: Project): Mutation<void, DirectoryReading> {
  return {
    owner: projectsOwner,
    record: () => ["project", project.id],
    write: (_, context) => load(context, project, "POST"),
    effects(outcome, _, cache) {
      cache.replace(directoryResource(project), outcome);
    },
  };
}

export function isCurrentDirectory(data: Directory | null | undefined, project: Project) {
  return (
    !!data &&
    data.location_id === project.location_id &&
    (data.location_revision === undefined || data.location_revision === project.location_revision)
  );
}
