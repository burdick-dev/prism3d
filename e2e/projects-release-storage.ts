import { expect, type Page } from "@playwright/test";

/** Read the real Projects Settings API with the package's verified session. */
export async function expectDefaultLocalLibrary(page: Page) {
  const response = await page.request.get("/api/projects/storage/settings");
  expect(response.status()).toBe(200);
  expect(await response.json()).toMatchObject({
    can_add_s3: false,
    locations: expect.arrayContaining([
      expect.objectContaining({
        name: "Workshop Library",
        kind: "filesystem",
        is_default: true,
        available: true,
        external: null,
      }),
    ]),
  });
}
