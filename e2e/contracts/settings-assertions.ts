import type { Page } from "@playwright/test";

export function categories(page: Page) {
  return page.getByRole("navigation", { name: "Settings categories", exact: true });
}
