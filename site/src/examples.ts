import type { Endpoint } from "./openapi.ts";

function body(type: string, value: unknown) {
  if (type !== "application/x-www-form-urlencoded") return JSON.stringify(value, null, 2);
  if (typeof value !== "object" || !value) throw new Error(`Invalid form example for ${type}`);
  const form = new URLSearchParams();
  for (const [name, field] of Object.entries(value)) form.append(name, String(field));
  return form.toString();
}

export function examples(operation: Endpoint) {
  const lines = [`${operation.method} ${operation.path}`];
  if (operation.grants.length) lines.push("Authorization: Bearer <token>");
  const request = lines.join("\n");
  const requests = Object.entries(operation.requestBody?.content ?? {}).flatMap(([type, media]) =>
    Object.values(media.examples).map(({ value }) => ({
      label: "Request",
      text: `${request}\nContent-Type: ${type}\n\n${body(type, value)}`,
    })),
  );
  if (!requests.length) requests.push({ label: "Request", text: request });
  const responses = Object.entries(operation.responses).flatMap(([status, response]) =>
    Object.entries(response.content).flatMap(([type, media]) =>
      Object.values(media.examples).map(({ value }) => ({
        label: `Response · ${status} · ${type}`,
        text: body(type, value),
      })),
    ),
  );
  return [...requests, ...responses];
}
