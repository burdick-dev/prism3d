import type { RequestContext } from "@prism3d/shared/runtime";

export const host = { id: "host" };

export class RequestFailure extends Error {
  constructor(
    message: string,
    readonly status = 0,
    readonly code?: string,
    readonly ingressDenied = false,
  ) {
    super(message);
  }
}

export type Outcome<T> = { ok: true; data: T } | { ok: false; error: RequestFailure };

export async function outcome<T>(work: () => Promise<T>, fallback: string): Promise<Outcome<T>> {
  try {
    return { ok: true, data: await work() };
  } catch (error) {
    return { ok: false, error: error instanceof RequestFailure ? error : new RequestFailure(fallback) };
  }
}

export const object = (value: unknown): Record<string, unknown> => {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    // This boundary has established that the JSON value is an object; fields still need decoding.
    return value as Record<string, unknown>;
  }
  throw new TypeError("Expected an object");
};

export const list = <T>(value: unknown, decode: (entry: unknown) => T): T[] => {
  if (Array.isArray(value)) return value.map(decode);
  throw new TypeError("Expected a list");
};

export const text = (value: unknown): string => {
  if (typeof value !== "string") throw new TypeError("Expected text");
  return value;
};

export const optionalText = (value: unknown) => (value == null ? null : text(value));

type Options = {
  method?: "PUT" | "POST" | "DELETE";
  body?: unknown;
  redact?: string | undefined;
  noContent?: boolean;
};

async function refusal(response: Response, fallback: string, redact: string | undefined) {
  const denied = response.status === 401 || response.headers.get("X-Filament-Access") === "denied";
  const payload: unknown = await response.json().catch(() => null);
  const { error, code } = payload && typeof payload === "object" && !Array.isArray(payload) ? object(payload) : {};
  const message = denied ? "Sign in again to continue." : (typeof error === "string" && error.trim()) || fallback;
  return new RequestFailure(
    redact ? message.replaceAll(redact, "[redacted]") : message,
    response.status,
    typeof code === "string" ? code : undefined,
    denied,
  );
}

export async function answer<T>(
  { request, signal }: RequestContext,
  path: string,
  fallback: string,
  decode: (value: unknown) => T,
  options: Options = {},
): Promise<T> {
  const headers = new Headers({ Accept: "application/json" });
  if (options.body !== undefined) headers.set("Content-Type", "application/json");
  try {
    const response = await request(path, {
      method: options.method ?? "GET",
      headers,
      body: options.body === undefined ? null : JSON.stringify(options.body),
    });
    if (!response.ok) throw await refusal(response, fallback, options.redact);
    if (options.noContent && response.status !== 204) throw new RequestFailure(fallback);
    return decode(response.status === 204 ? null : await response.json());
  } catch (error) {
    signal.throwIfAborted();
    throw error instanceof RequestFailure ? error : new RequestFailure(fallback);
  }
}

export async function noContent(
  context: RequestContext,
  path: string,
  fallback: string,
  options: Options,
): Promise<null> {
  return answer(context, path, fallback, () => null, { ...options, noContent: true });
}
