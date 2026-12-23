import type { BrowserRuntime, DataOwner, Mutation, ReadValue, RequestContext, Resource } from "@prism3d/shared/runtime";
import { type Clip, isLibrary, type Library, type RecordingId, type RenderId, type Setting } from "./library";

const owner: DataOwner = { id: "printers" };
const path = "timelapses";
const clipPath = ({ id }: Clip) => `${path}/${encodeURIComponent(id)}`;
const denied = (status: number) => status === 401 || status === 403;

type AccessLost = { readonly status: "signed-out" | "forbidden" };
export type LibraryResult = { readonly status: "available"; readonly library: Library } | AccessLost;

export const libraryResource: Resource<LibraryResult> = {
  owner,
  key: [path],
  staleTime: 0,
  async read({ request, session }) {
    if (session.access.role !== "admin") return { status: "forbidden" };
    const response = await request(path);
    if (denied(response.status)) return { status: response.status === 401 ? "signed-out" : "forbidden" };
    if (!response.ok) throw new Error("Could not read timelapses");
    const body: unknown = await response.json();
    if (!isLibrary(body)) throw new Error("Invalid timelapses response");
    return { status: "available", library: body };
  },
};

export function libraryAnswer(read: ReadValue<LibraryResult> | undefined) {
  return read?.status === "ready" || read?.status === "failed" ? read.data : undefined;
}

export type Change =
  | { readonly type: "render"; readonly clip: Clip; readonly body: FormData }
  | { readonly type: "attach"; readonly clip: Clip; readonly choiceId: RecordingId }
  | { readonly type: "cancel"; readonly clip: Clip; readonly renderId: RenderId }
  | { readonly type: "retry" | "delete"; readonly clip: Clip };

export type ChangeOutcome = { readonly status: "saved" | "conflict" | "failed" } | AccessLost;

function json(body: object, method = "POST") {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
}

function write(change: Change, { request }: RequestContext) {
  const url = clipPath(change.clip);
  switch (change.type) {
    case "delete":
      return request(url, { method: "DELETE" });
    case "render":
      return request(`${url}/render`, {
        method: "POST",
        headers: { "X-Prism3D-Timelapse": "1", "X-Prism3D-Timelapse-Revision": change.clip.revision },
        body: change.body,
      });
    case "cancel":
      return request(`${url}/cancel`, json({ render_id: change.renderId }));
    case "attach":
      return request(`${url}/attach`, json({ choice_id: change.choiceId }));
    case "retry":
      return request(`${url}/retry`, json({}));
    default:
      change satisfies never;
      throw new Error("Unknown timelapse change");
  }
}

function writeResult(response: Response): ChangeOutcome {
  if (denied(response.status)) return { status: response.status === 401 ? "signed-out" : "forbidden" };
  if (response.status === 409) return { status: "conflict" };
  return { status: response.ok ? "saved" : "failed" };
}

export const changeLibrary: Mutation<Change, ChangeOutcome> = {
  owner,
  record: (change) => [path, change.clip.id],
  async write(change, context) {
    if (context.session.access.role !== "admin") return { status: "forbidden" };
    return writeResult(await write(change, context));
  },
  effects(result, _input, cache) {
    if (result.status === "signed-out" || result.status === "forbidden") {
      cache.replace(libraryResource, { status: result.status });
    } else if (result.status !== "failed") {
      cache.invalidate(libraryResource.key);
    }
  },
};

type SettingsResult = "saved" | "conflict";
type CaptureChange =
  | { readonly type: "save"; readonly printers: readonly Setting[] }
  | { readonly type: "verify"; readonly previous: SettingsResult };
type CaptureOutcome =
  | { readonly status: SettingsResult; readonly answer: LibraryResult }
  | { readonly status: "verify"; readonly previous: SettingsResult }
  | { readonly status: "failed" }
  | AccessLost;

async function checkSettings(previous: SettingsResult, context: RequestContext): Promise<CaptureOutcome> {
  try {
    // The PUT/409 has no library body. Neither can safely unlock the form against the old modes.
    return { status: previous, answer: await libraryResource.read(context) };
  } catch {
    return { status: "verify", previous };
  }
}

export const changeCapture: Mutation<CaptureChange, CaptureOutcome> = {
  owner,
  record: () => [path, "settings"],
  async write(change, context) {
    if (context.session.access.role !== "admin") return { status: "forbidden" };
    if (change.type === "verify") return checkSettings(change.previous, context);
    const result = writeResult(await context.request(`${path}/settings`, json({ printers: change.printers }, "PUT")));
    if (result.status === "conflict" || result.status === "saved") return checkSettings(result.status, context);
    return { status: result.status };
  },
  effects(result, input, cache) {
    if ("answer" in result) cache.replace(libraryResource, result.answer);
    else if (result.status === "signed-out" || result.status === "forbidden") {
      cache.replace(libraryResource, { status: result.status });
    } else if (result.status === "verify" && input.type === "save") {
      cache.invalidate(libraryResource.key);
    }
  },
};

export function videoUrl(apiBase: string, clip: Clip) {
  return `${apiBase}${clipPath(clip)}/video?revision=${encodeURIComponent(clip.revision)}`;
}

export function publicHref(runtime: BrowserRuntime, path: "/" | "/timelapses" | "/timelapses?view=settings") {
  // The release installs Printers at /api/printers/ under the document's validated ingress prefix.
  const ingress = runtime.apiBase(owner.id)?.replace(/\/api\/printers\/$/, "") ?? "";
  return `${ingress}${path}`;
}
