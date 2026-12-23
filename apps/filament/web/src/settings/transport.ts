import type { RequestContext } from "@prism3d/shared/runtime";

export const filament = { id: "filament" };
export const host = { id: "host" };

export type Body = Record<string, unknown>;

export function record(value: unknown): value is Body {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function text(value: unknown): value is string {
  return typeof value === "string";
}

export function nullableText(value: unknown): value is string | null {
  return value === null || text(value);
}

export function optionalText(value: unknown): value is string | null | undefined {
  return value === undefined || nullableText(value);
}

export function texts(value: unknown): value is string[] {
  return Array.isArray(value) && value.every(text);
}

export function boolean(value: unknown): value is boolean {
  return typeof value === "boolean";
}

/** Each field of a wire record must be validated, including explicitly optional fields. */
export function shape<T extends Body>(fields: { [K in keyof T]-?: (value: unknown) => value is T[K] }) {
  return (value: unknown): value is T =>
    record(value) && Object.entries<(value: unknown) => boolean>(fields).every(([key, check]) => check(value[key]));
}

export function list<T>(value: unknown, item: (value: unknown) => value is T): T[] {
  if (Array.isArray(value) && value.every(item)) return value;
  throw new TypeError("Invalid Settings list");
}

export class Refusal extends Error {
  constructor(
    readonly status: number,
    message: string,
    readonly code?: string,
  ) {
    super(message);
  }
}

export function admissionLost(error: unknown) {
  return error instanceof Refusal && [401, 403, 404].includes(error.status);
}

export async function refusal(response: Response, fallback: string) {
  const body: unknown = await response.json().catch(() => null);
  const message = record(body) && text(body["error"]) ? body["error"].trim() : "";
  const code = record(body) && text(body["code"]) ? body["code"] : undefined;
  return httpRefusal(response, message || fallback, code);
}

export function httpRefusal(response: Response, message: string, code?: string) {
  return new Refusal(response.status, message, code);
}

export async function send({ request }: RequestContext, path: string, method = "GET", body?: unknown) {
  const headers = new Headers({ Accept: "application/json" });
  if (body !== undefined) headers.set("Content-Type", "application/json");
  return request(path, { headers, method, ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
}

export async function answer(response: Response, fallback: string): Promise<Body> {
  if (!response.ok) throw await refusal(response, fallback);
  const body: unknown = await response.json();
  if (record(body)) return body;
  throw new TypeError("Invalid Settings answer");
}

export function day(time: string): string {
  return new Date(time).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
}

export const unchanged = "Nothing was changed. Try again.";
export const unconfirmed =
  "The connection dropped, so the change could not be confirmed. The list shows what was saved.";
