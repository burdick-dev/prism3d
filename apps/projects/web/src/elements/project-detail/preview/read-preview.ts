import type { RequestContext, Resource } from "@prism3d/shared/runtime";
import { type FileRevision, revisionPath } from "../../../project-files/file-api";
import { projectDownload } from "../../../screen/library";
import { projectsOwner } from "../../../screen/owner";
import { formatOf, type PreviewFormat } from "./format";
import { checkSize, PreviewProblem, plainText } from "./limits";
import { packedBytes, triangles } from "./mesh";
import { raster } from "./raster";

export type PreviewRevision = Pick<FileRevision, "id" | "file_name" | "size">;

const nativeLimit = 8 * 1024 * 1024;
const textLimit = 512 * 1024;

function source(project: string, revision: PreviewRevision, format: PreviewFormat) {
  if (format === "3mf") {
    const url = `${revisionPath(project, revision.id)}/mesh`;
    return { url, size: null, limit: packedBytes };
  }
  const limit = format === "text" ? textLimit : nativeLimit;
  if (revision.size !== null) checkSize(revision.size, limit);
  const url = projectDownload({ id: project, revision_id: revision.id }, "original");
  return { url, size: revision.size, limit };
}

function decode(format: PreviewFormat, bytes: Uint8Array<ArrayBuffer>) {
  if (format === "text") return plainText(bytes);
  if (["png", "jpeg", "webp"].includes(format)) return raster(format, bytes);
  return triangles(format, bytes);
}

export async function readPreview(project: string, revision: PreviewRevision, context: RequestContext) {
  const format = formatOf(revision.file_name);
  if (!format) throw new PreviewProblem("Preview is not supported for this file type.");
  const { url, size, limit } = source(project, revision, format);
  const stop = AbortSignal.any([context.signal, AbortSignal.timeout(30_000)]);
  try {
    const response = await context.request(url, {
      signal: stop,
      redirect: "error",
      mode: "same-origin",
      cache: "no-store",
    });
    const bytes = await readBytes(response, limit, size, stop);
    return decode(format, bytes);
  } catch (error) {
    if (error instanceof PreviewProblem) throw error;
    throw new PreviewProblem("Could not preview this revision. Try again.");
  }
}

export function previewResource(project: string, revision: PreviewRevision): Resource<string | Blob | Float32Array> {
  return {
    owner: projectsOwner,
    key: ["revision-preview", project, revision.id, revision.file_name, revision.size],
    staleTime: 0,
    read: (context) => readPreview(project, revision, context),
  };
}

const problems = new Map<number, readonly [message: string, code: string]>([
  [404, ["This revision is not available.", "not_available"]],
  [422, ["This model cannot be previewed. It may be invalid or too large.", "unpreviewable"]],
  [503, ["Preview is temporarily unavailable. Try again later.", "unavailable"]],
]);

function validate(response: Response) {
  const fallback = "Could not load this preview. Try again.";
  const [message, code] = problems.get(response.status) ?? [fallback, "load_failed"];
  if (response.status !== 200) throw new PreviewProblem(message, code);
  if (response.redirected) throw new PreviewProblem(fallback, "load_failed");
}

function checkLength(actual: number, expected: number | null) {
  if (!actual || (expected !== null && actual !== expected)) throw new PreviewProblem("Incomplete preview. Try again.");
}

function expectedSize(headers: Headers, limit: number, size: number | null) {
  const length = headers.get("Content-Length");
  if (length === null) return size;
  if (!/^\d+$/.test(length)) throw new PreviewProblem("Invalid file size.");
  const bytes = Number(length);
  checkSize(bytes, limit);
  if (headers.has("Content-Encoding")) return size;
  checkLength(bytes, size);
  return bytes;
}

function attachmentSize(headers: Headers, limit: number, size: number | null) {
  const type = headers.get("Content-Type")?.split(";")[0]?.trim().toLowerCase();
  if (type !== "application/octet-stream") throw new PreviewProblem("Unexpected file type.");
  return expectedSize(headers, limit, size);
}

async function readBytes(response: Response, limit: number, size: number | null, signal: AbortSignal) {
  const reader = response.body?.getReader();
  try {
    signal.throwIfAborted();
    validate(response);
    const length = attachmentSize(response.headers, limit, size);
    const bytes = await collect(reader, length ?? limit, signal);
    checkLength(bytes.length, length);
    return bytes;
  } finally {
    void reader?.cancel().catch(() => {});
  }
}

async function collect(
  reader: ReadableStreamDefaultReader<Uint8Array> | undefined,
  limit: number,
  signal: AbortSignal,
) {
  if (!reader) throw new PreviewProblem("The preview is empty.");
  // One bounded buffer even if a response is split into many tiny chunks.
  const data = new Uint8Array(limit);
  let used = 0;
  while (true) {
    const chunk = await reader.read();
    signal.throwIfAborted();
    if (chunk.done) return data.subarray(0, used);
    checkSize(used + chunk.value.length, limit);
    data.set(chunk.value, used);
    used += chunk.value.length;
  }
}
