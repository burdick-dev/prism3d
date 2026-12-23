import type { Page } from "@playwright/test";
import { browserOrigin } from "./settings";

export function categories(page: Page) {
  return page.getByRole("navigation", { name: "Settings categories", exact: true });
}

export async function guardContributionRequests(page: Page) {
  const unexpected: string[] = [];
  // Page routes still supply the scenario's exact responses. Only unmatched reads may reach the fixture server.
  await page.context().route("**/*", (route) => {
    const request = route.request();
    if (request.method() === "GET" && new URL(request.url()).origin === browserOrigin) return route.fallback();
    unexpected.push(`${request.method()} ${request.url()}`);
    return route.abort();
  });
  return unexpected;
}
