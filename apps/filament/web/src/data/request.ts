import { type RequestContext, RuntimeError, runtimeFor } from "@prism3d/shared/runtime";
import { isIngress } from "../app-path";
import { signInHere } from "../host";
import { filament } from "./changes";
import { SignedOut } from "./errors";
import { type PlacementReview, placementHeader } from "./placement-review";
import { publishWrite, recordKey } from "./write-effects";

export { SignedOut } from "./errors";

const filamentBase = "/api/filament";
const hostBase = "/api/";
const host = { id: "host" };

function endpoint(path: string) {
  if (path.startsWith(`${filamentBase}/`)) return { owner: filament, url: path.slice(filamentBase.length + 1) };
  if (path.startsWith(hostBase)) return { owner: host, url: path.slice(hostBase.length) };
  throw new TypeError("Expected a Filament or Host API path");
}

async function sendRequest(path: string, init: RequestInit, context: RequestContext) {
  const headers = new Headers(init.headers);
  const { access } = context.session;
  if (isIngress() && access.role !== "guest") headers.set("X-Filament-If-Profile", access.profile);
  return context.request(endpoint(path).url, { ...init, headers });
}

function accessDenied(response: Response) {
  return (
    response.status === 401 ||
    ([403, 503].includes(response.status) && response.headers.get("X-Filament-Access") === "denied")
  );
}

/** Integrations may fail without sending a local user to sign-in. */
export async function request(path: string, init: RequestInit, context: RequestContext): Promise<Response> {
  const response = await sendRequest(path, init, context);
  if (isIngress() && accessDenied(response)) throw new SignedOut(path);
  return response;
}

export async function answer(path: string, init: RequestInit, context: RequestContext): Promise<Response> {
  const response = await request(path, init, context);
  if (response.status === 401) {
    window.location.assign(signInHere());
    throw new SignedOut(path);
  }
  return response;
}

function submission(method: string, body: unknown, signal?: AbortSignal, review?: PlacementReview): RequestInit {
  const file = body instanceof Blob;
  return {
    method,
    headers: {
      Accept: "application/json",
      "Content-Type": file ? "application/octet-stream" : "application/json",
      ...(review === undefined ? {} : { [placementHeader]: review }),
    },
    body: file ? body : JSON.stringify(body),
    ...(signal === undefined ? {} : { signal }),
  };
}

/** Changes and uploads distinguish no reply from a refusal. */
export async function submit(
  method: string,
  path: string,
  body?: unknown,
  signal?: AbortSignal,
  review?: PlacementReview,
) {
  const { owner, url } = endpoint(path);
  try {
    return await runtimeFor(document)
      .mutate(
        {
          owner,
          record: () => recordKey(url, method),
          async write(_, context) {
            const response = await answer(path, submission(method, body, signal, review), context);
            const changes = owner.id === filament.id ? await publishWrite(url, method, response) : undefined;
            return { response, changes };
          },
          effects({ changes }, _, cache) {
            changes?.(cache);
          },
        },
        undefined,
      )
      .then(({ response }) => response);
  } catch (error) {
    if (signal?.aborted || (error instanceof SignedOut && !isIngress())) throw error;
    if (error instanceof RuntimeError && error.code === "session-changed") throw new SignedOut(path);
    return null;
  }
}
