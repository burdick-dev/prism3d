import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import "../../shared/web/__tests__/setup.ts";
import { OpenApiReferenceError, readOperations } from "../src/openapi.ts";

function page(path: string) {
  const template = document.createElement("template");
  template.innerHTML = readFileSync(join(import.meta.dirname, "../dist/developers", path, "index.html"), "utf8");
  return template.content;
}

function blocks(path: string) {
  return Array.from(page(path).querySelectorAll("article pre code"), (el) => el.textContent);
}

test.each(["#/components/schemas/Missing", "#/components/schemas/Loop", "https://example.invalid/schema.json"])(
  "the build rejects unresolved, circular and external definitions: %s",
  (reference) => {
    const fixture = { components: { schemas: { Loop: { $ref: reference } } } };
    try {
      readOperations("example", JSON.stringify(fixture));
      throw new Error("accepted an invalid reference");
    } catch (error) {
      expect(error).toBeInstanceOf(OpenApiReferenceError);
      expect(error).toMatchObject({ reference });
    }
  },
);

test("an inherited grant, a parameter override and a nested schema follow the contract", () => {
  const name = { in: "query", name: "kind", schema: { type: "string" } };
  const fixture = {
    info: { title: "Test" },
    servers: [{ url: "/v1" }],
    security: [{ client: [] }],
    components: {
      securitySchemes: { client: { type: "oauth2", flows: { clientCredentials: { tokenUrl: "/token", scopes: {} } } } },
      schemas: { Kind: { type: "string", enum: ["A", "B"] } },
    },
    paths: {
      "/items": {
        parameters: [name],
        get: {
          operationId: "list",
          tags: ["Items"],
          summary: "List",
          parameters: [{ ...name, schema: { $ref: "#/components/schemas/Kind" } }],
          responses: { 204: { description: "Empty" } },
        },
      },
    },
  };
  const [entry] = readOperations("example", JSON.stringify(fixture));
  expect(entry?.grants).toEqual([{ tokenUrl: "/token", scopes: [] }]);
  expect(entry?.parameters).toEqual([
    { name: "kind", in: "query", required: false, schema: { type: "string", enum: ["A", "B"] } },
  ]);
});

test("the read-only grant stays in the form body and returns the requested scope", () => {
  const [request, response] = blocks("guides");
  const [headers, form] = request?.split("\n\n") ?? [];
  expect(headers?.split("\n")).toEqual([
    "POST /api/filament/v1/token HTTP/1.1",
    "Host: workshop.example",
    "Content-Type: application/x-www-form-urlencoded",
    `Content-Length: ${form?.length}`,
  ]);
  expect(Object.fromEntries(new URLSearchParams(form))).toEqual({
    grant_type: "client_credentials",
    client_id: "CLIENT_ID",
    client_secret: "CLIENT_SECRET",
    scope: "spools:read",
  });
  expect(JSON.parse(response ?? "null")).toEqual({
    access_token: "ACCESS_TOKEN",
    token_type: "Bearer",
    expires_in: 3600,
    scope: "spools:read",
  });
});

test("inventory sends the bearer header on both pages and carries the opaque cursor forward", () => {
  const [first, result, second] = blocks("guides/inventory");
  expect(first?.split("\n")).toEqual([
    "GET /api/filament/v1/spools?limit=1 HTTP/1.1",
    "Host: workshop.example",
    "Authorization: Bearer ACCESS_TOKEN",
  ]);
  const response = JSON.parse(result ?? "null");
  expect(response.items[0].amount.remaining).toEqual({ value: 0, unit: "g" });
  expect(second?.split("\n")).toEqual([
    `GET /api/filament/v1/spools?limit=1&cursor=${response.next} HTTP/1.1`,
    "Host: workshop.example",
    "Authorization: Bearer ACCESS_TOKEN",
  ]);
});

test("Spoolman uses a server request without credentials and JSON-encoded extras in the array", () => {
  const [request, result] = blocks("guides/spoolman");
  expect(request?.split("\n")).toEqual(["GET /spoolman/api/v1/spool HTTP/1.1", "Host: workshop.example"]);
  const [spool] = JSON.parse(result ?? "null");
  expect(spool.id).toBe(31);
  expect(JSON.parse(spool.extra.code)).toBe("P3X8R");
});

test("the catalog walkthrough connects its producer, catalog reads and workshop spool reads", () => {
  const catalog = page("architecture/filament-catalog");
  const links = Array.from(catalog.querySelectorAll("article a"), (a) => a.getAttribute("href"));
  expect(links).toEqual(
    expect.arrayContaining([
      "https://github.com/prism3d-app/prism3d-filament-catalog",
      "/developers/api/filament/searchCatalog/",
      "/developers/api/filament/getCatalogColor/",
      "/developers/api/filament/getCatalogFilament/",
      "/developers/api/filament/getSpool/",
    ]),
  );
});

test("the reference keeps identical operation IDs separate and resolves inherited parameters", () => {
  const filament = page("api/filament/getSpool");
  const spoolman = page("api/spoolman/getSpool");
  expect(filament.querySelector("article p code")?.textContent).toBe("/api/filament/v1/spools/{code}");
  expect(spoolman.querySelector("article p code")?.textContent).toBe("/spoolman/api/v1/spool/{spool_id}");
  expect(filament.querySelector("tbody td")?.textContent).toBe("code");
  expect(spoolman.querySelector("tbody td")?.textContent).toBe("spool_id");
  expect(filament.querySelector("article li code")?.textContent).toBe("spools:read");
  expect(spoolman.querySelector("article li code")).toBeNull();
});

test("the inline request preserves form encoding and keeps its schema separate from the response", () => {
  const token = page("api/filament/getToken");
  const request = token.querySelector('pre[aria-label="Request example · application/x-www-form-urlencoded"]');
  const [headers, body] = request?.textContent.split("\n\n") ?? [];
  expect(headers?.split("\n")).toEqual([
    "POST /api/filament/v1/token",
    "Content-Type: application/x-www-form-urlencoded",
  ]);
  expect(new URLSearchParams(body).get("grant_type")).toBe("client_credentials");
  const response = token.querySelector("#response-200 pre");
  expect(JSON.parse(response?.textContent ?? "null").token_type).toBe("Bearer");
});

test("Spoolman keeps every named example under the matching request or error", () => {
  const use = page("api/spoolman/useSpool");
  const requests = use.querySelectorAll('#request-panel pre[aria-label^="Request example"]');
  expect(Array.from(requests, (node) => JSON.parse(node.textContent.split("\n\n")[1] ?? "null"))).toEqual([
    { use_length: 1250.4 },
    { use_weight: 5.3 },
  ]);
  const error = use.querySelector("#response-400");
  expect(Array.from(error?.querySelectorAll("summary") ?? [], (node) => node.textContent.trim())).toEqual([
    "Example · both",
    "Example · neither",
    "Example · nothing",
    "Schema",
  ]);
  expect(error?.querySelector("details[open]")).toBeNull();
  const errors = error?.querySelectorAll('pre[aria-label^="400 example"]') ?? [];
  expect(Array.from(errors, (node) => JSON.parse(node.textContent))).toEqual([
    { message: expect.any(String) },
    { message: expect.any(String) },
    { message: expect.any(String) },
  ]);
});

test("the label operation carries every format, its default and the binary response types", () => {
  const label = page("api/filament/drawSpoolLabel");
  const format = label.querySelector("tbody tr:nth-child(2)");
  expect(format?.querySelector("td:nth-child(3)")?.textContent).toBe("png | svg | pdf");
  expect(format?.querySelector("td:last-child code")?.textContent).toBe("png");
  const binary = label.querySelector("#response-200");
  expect(Array.from(binary?.querySelectorAll("pre") ?? [], (el) => el.getAttribute("aria-label"))).toEqual([
    "200 schema · image/png",
    "200 schema · image/svg+xml",
    "200 schema · application/pdf",
  ]);
  const empty = page("api/filament/deleteSpool").querySelector("#response-204");
  expect(empty?.querySelector("strong")?.textContent).toBe("204");
  expect(empty?.querySelector("pre")).toBeNull();
});

test("a contributor can run and stop the source checkout without navigating to repository files", () => {
  const contribution = page("contribute");
  expect(contribution.querySelector("article a")?.getAttribute("href")).toBe("https://github.com/prism3d-app/prism3d");
  expect(Array.from(contribution.querySelectorAll("pre code"), (el) => el.textContent.split("\n"))).toEqual([
    [
      "git clone https://github.com/prism3d-app/prism3d.git",
      "cd prism3d",
      "docker compose up --build -d --wait",
      "docker compose ps",
    ],
    ["docker compose down"],
  ]);
});
