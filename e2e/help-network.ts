import { expect, type Page } from "@playwright/test";

/** Keep even a broken publication off the Internet, and fail if it tried to leave this release. */
export async function onlyAppOrigin(page: Page) {
  const origin = new URL(page.url()).origin;
  const external: string[] = [];
  page.on("request", (request) => {
    if (new URL(request.url()).origin !== origin) external.push(request.url());
  });
  await page.route("**/*", (route) =>
    new URL(route.request().url()).origin === origin ? route.continue() : route.abort(),
  );
  return () => expect(external).toEqual([]);
}
