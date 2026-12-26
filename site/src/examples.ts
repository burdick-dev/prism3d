import type { Endpoint } from "./openapi.ts";

export function exampleBody(type: string, value: unknown) {
  if (type !== "application/x-www-form-urlencoded") return JSON.stringify(value, null, 2);
  if (typeof value !== "object" || !value) throw new Error(`Invalid form example for ${type}`);
  const form = new URLSearchParams();
  for (const [name, field] of Object.entries(value)) form.append(name, String(field));
  return form.toString();
}

export function requestHeaders(operation: Endpoint) {
  const lines = [`${operation.method} ${operation.path}`];
  if (operation.grants.length) lines.push("Authorization: Bearer <token>");
  return lines.join("\n");
}
