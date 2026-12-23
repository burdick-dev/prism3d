import { appRequest, isIngress, reportIngressDenial } from "../../app-path";
import { loginPath } from "../../sign-in/flow";

/** The host is handling lost access; don't show a second error in the inventory. */
export class SignedOut extends Error {}

/** An optional integration can fail without sending a local user to sign-in. */
export async function request(path: string, init?: RequestInit): Promise<Response> {
  const response = await appRequest(path, init);
  if (reportIngressDenial(response)) throw new SignedOut(path);
  return response;
}

export async function answer(path: string, init?: RequestInit): Promise<Response> {
  const response = await request(path, init);
  if (response.status === 401) {
    window.location.assign(loginPath(window.location.pathname + window.location.search));
    throw new SignedOut(path);
  }
  return response;
}

/** Changes and uploads distinguish no reply from a refusal. Cancellation and local redirects still throw. */
export async function submit(
  method: string,
  path: string,
  body?: unknown,
  signal?: AbortSignal,
  headers?: Record<string, string>,
) {
  try {
    const file = body instanceof Blob;
    return await answer(path, {
      method,
      credentials: "same-origin",
      headers: {
        Accept: "application/json",
        "Content-Type": file ? "application/octet-stream" : "application/json",
        ...headers,
      },
      body: file ? body : JSON.stringify(body),
      ...(signal === undefined ? {} : { signal }),
    });
  } catch (error) {
    // Ingress replaces the editor in place. Let Save finish cleanup (including any open label tab).
    if (signal?.aborted || (error instanceof SignedOut && !isIngress())) throw error;
    return null;
  }
}
