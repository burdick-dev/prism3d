import { expect, type Page } from "@playwright/test";

export async function openSettings(
  page: Page,
  role: "member" | "admin" = "member",
  ...capabilities: ("climate" | "invoice-ai")[]
) {
  const unexpected: string[] = [];
  await page.context().route("**/api/**", async (route) => {
    const { pathname } = new URL(route.request().url());
    const method = route.request().method();
    if (method === "GET") {
      switch (pathname) {
        case "/api/session/permissions":
          return route.fulfill({ json: { role, profile: "fixture", version: 1, printer_ids: null } });
        case "/api/people":
          return route.fulfill({ json: { you: "fixture", people: [], invites: [] } });
        case "/api/identity-providers":
          return route.fulfill({ json: [] });
        case "/api/sign-in":
          return route.fulfill({ json: { passkeys: true } });
        case "/api/sign-in-policy":
          return route.fulfill({ json: { required: true } });
        case "/api/settings/release-updates":
          if (role === "admin") return route.fulfill({ json: { enabled: false, installed: null, result: null } });
          break;
      }
    }
    unexpected.push(`${method} ${pathname}`);
    await route.abort();
  });
  await page.goto(capabilities.length ? `/settings?${capabilities.join("&")}` : "/settings");
  await expect(page.getByRole("heading", { name: "Settings", exact: true })).toBeVisible();
  return unexpected;
}
