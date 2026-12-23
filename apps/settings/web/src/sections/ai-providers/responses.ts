import { type RequestContext, type Resource, RuntimeError } from "@prism3d/shared/runtime";

export const kindLabel = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  gemini: "Google Gemini",
  xai: "xAI",
  chatgpt: "ChatGPT",
  openai_compatible: "OpenAI-compatible",
};

export type Kind = keyof typeof kindLabel;
export type ProviderId = string;

/** The host never returns the key, only whether one is saved. */
export type Provider = {
  readonly id: ProviderId;
  readonly kind: Kind;
  readonly address: string | null;
  readonly confirmed_host: string | null;
  readonly has_key: boolean;
  readonly shared: boolean;
  readonly updated_at: string;
};

export type Providers = { readonly providers: readonly Provider[]; readonly keeps_keys: boolean };
export type Draft = { readonly address: string; readonly key: string };
export type Problem = { readonly message: string; readonly code?: string | undefined };

export const host = { id: "host" };
export const path = "ai/providers";
export const readFailed = "Could not read the AI providers.";

export type Outcome<T> =
  | { readonly status: "ok"; readonly data: T }
  | { readonly status: "stopped" }
  | { readonly status: "failed"; readonly problem: Problem; readonly http?: number | undefined };

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isKind(value: unknown): value is Kind {
  return typeof value === "string" && Object.hasOwn(kindLabel, value);
}

function isNullableText(value: unknown) {
  return value === null || typeof value === "string";
}

function isProvider(value: unknown): value is Provider {
  return (
    object(value) &&
    typeof value["id"] === "string" &&
    isKind(value["kind"]) &&
    isNullableText(value["address"]) &&
    isNullableText(value["confirmed_host"]) &&
    typeof value["has_key"] === "boolean" &&
    typeof value["shared"] === "boolean" &&
    typeof value["updated_at"] === "string"
  );
}

export function provider(value: unknown): Provider {
  if (!isProvider(value)) throw new TypeError("Invalid AI provider");
  const { id, kind, address, confirmed_host, has_key, shared, updated_at } = value;
  return { id, kind, address, confirmed_host, has_key, shared, updated_at };
}

function providers(value: unknown): Providers {
  if (!object(value)) throw new TypeError("Invalid AI provider list");
  const { providers, keeps_keys } = value;
  if (!Array.isArray(providers) || typeof keeps_keys !== "boolean") throw new TypeError("Invalid AI provider list");
  return { providers: providers.map(provider), keeps_keys };
}

export function signInAddress(value: unknown) {
  const address = object(value) ? value["address"] : null;
  if (typeof address !== "string" || URL.parse(address)?.protocol !== "https:") {
    throw new TypeError("Invalid ChatGPT sign-in link");
  }
  return address;
}

class RequestFailure extends Error {
  constructor(
    message: string,
    readonly http: number,
    readonly code?: string,
  ) {
    super(message);
  }
}

export function accessLost(error: Error) {
  return error instanceof RequestFailure && error.http === 401;
}

export type Request = {
  readonly path: string;
  readonly method?: string;
  readonly body?: unknown;
  readonly redact?: readonly string[];
};

export async function response(context: RequestContext, options: Request, fallback: string) {
  const answer = await context.request(options.path, jsonRequest(options));
  if (!answer.ok) throw await refusal(answer, fallback, options.redact);
  return answer;
}

function jsonRequest({ method = "GET", body: payload }: Request): RequestInit {
  const headers = new Headers({ Accept: "application/json" });
  const body = JSON.stringify(payload);
  if (body === undefined) return { method, headers };
  headers.set("Content-Type", "application/json");
  return { method, headers, body };
}

async function refusal(answer: Response, fallback: string, secrets?: readonly string[]) {
  const value: unknown = await answer.json().catch(() => null);
  if (!object(value)) return new RequestFailure(scrub(fallback, secrets), answer.status);
  const { error, code } = value;
  const message = typeof error === "string" ? error.trim() : "";
  const reason = typeof code === "string" ? scrub(code, secrets) : undefined;
  return new RequestFailure(scrub(message || fallback, secrets), answer.status, reason);
}

function scrub(text: string, secrets: readonly string[] = []) {
  return secrets.reduce((safe, secret) => (secret ? safe.replaceAll(secret, "[redacted]") : safe), text);
}

export async function read(context: RequestContext) {
  try {
    return providers(await (await response(context, { path }, readFailed)).json());
  } catch (error) {
    if (error instanceof RequestFailure && error.http === 401) throw error;
    throw new Error(readFailed);
  }
}

/** Filament invoice settings use this same host resource and wire shape. */
export const aiProviders: Resource<Providers> = { owner: host, key: ["ai", "providers"], read };

export function failed(error: unknown, fallback: string): Outcome<never> {
  if (error instanceof RuntimeError) return { status: "stopped" };
  if (error instanceof RequestFailure) {
    return { status: "failed", http: error.http, problem: { message: error.message, code: error.code } };
  }
  return { status: "failed", problem: { message: fallback, code: "unreachable" } };
}
