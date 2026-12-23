import { test as base, expect, type Page, type Request } from "@playwright/test";

export const libraryApi = "/api/projects/library";
export const designsApi = "/api/projects/designs";
export const importScope = "test-import-scope";
export const importHeaders = { "X-Prism3D-Import-Scope": importScope };

export function answerRead(page: Page, path: string, json: unknown) {
  return page.route(
    (url) => url.pathname === path,
    (route) => (route.request().method() === "GET" ? route.fulfill({ json }) : route.fallback()),
  );
}

export function uploadForm(request: Request) {
  const body = request.postDataBuffer();
  const type = request.headers()["content-type"];
  if (!body || !type) throw new Error("Expected a multipart upload");
  return new Response(new Uint8Array(body), { headers: { "Content-Type": type } }).formData();
}

export function answerDestinations(page: Page) {
  return answerRead(page, "/api/projects/storage/destinations", {
    locations: [{ id: "workshop", name: "Workshop Library", kind: "managed", is_default: true, available: true }],
  });
}

export const test = base.extend({
  page: async ({ context, page, baseURL }, use) => {
    if (!baseURL) throw new Error("Projects browser tests require a base URL");
    const origin = new URL(baseURL).origin;
    const unexpected: string[] = [];
    const pageErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.message));
    await context.route(
      (url) => url.origin !== origin || url.pathname.startsWith("/api/"),
      async (route) => {
        const request = route.request();
        unexpected.push(`${request.method()} ${request.url()}`);
        await route.abort();
      },
    );

    // Supply the real host-access boundary, not a sign-in UI or a session override.
    await answerRead(page, "/api/session/permissions", {
      role: "member",
      profile: "test-maker",
      version: 1,
      printer_ids: null,
    });
    await page.route(`**${libraryApi}`, (route) =>
      route.request().method() === "GET"
        ? route.fulfill({ headers: importHeaders, json: { storage_configured: true, projects: [], inboxes: [] } })
        : route.fallback(),
    );
    await answerRead(page, designsApi, { scope: "maker-scope", revision: "initial-queue", items: [] });
    await use(page);
    expect(pageErrors, "uncaught Projects browser errors").toEqual([]);
    expect(unexpected, "requests outside the Projects browser fixture").toEqual([]);
  },
});
