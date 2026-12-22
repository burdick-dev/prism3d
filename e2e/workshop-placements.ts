import type { Page } from "@playwright/test";

interface Placement {
  readonly installed: readonly string[];
  readonly filamentAsset: string | undefined;
}

async function publishedUrl(page: Page, specifier: string) {
  const map = await page.locator('script[type="importmap"]').textContent();
  const url: unknown = JSON.parse(map ?? "{}").imports?.[specifier];
  if (typeof url !== "string") throw new Error(`No URL mapped for ${specifier}`);
  return url;
}

/** Read the deployment's published app set and element URLs, not service availability. */
export async function workshopPlacement(page: Page): Promise<Placement> {
  const text = await page.locator("script#prism3d-placements").textContent();
  if (!text) throw new Error("The Workshop document did not publish its app placement");
  const body: unknown = JSON.parse(text);
  if (
    !body ||
    typeof body !== "object" ||
    !("installed" in body) ||
    !Array.isArray(body.installed) ||
    !("elements" in body) ||
    !Array.isArray(body.elements)
  ) {
    throw new Error("Expected workshop app and element lists in the published placement");
  }
  const installed = body.installed.map((app: unknown) => {
    if (!app || typeof app !== "object" || !("id" in app) || typeof app.id !== "string") {
      throw new Error("Expected each installed workshop app to have an id");
    }
    return app.id;
  });
  const element: unknown = body.elements.find(
    (entry: unknown) =>
      entry &&
      typeof entry === "object" &&
      "owner" in entry &&
      entry.owner === "filament" &&
      "tag" in entry &&
      entry.tag === "filament-spool",
  );
  const filamentModule =
    element && typeof element === "object" && "module" in element && typeof element.module === "string"
      ? element.module
      : undefined;
  return { installed, filamentAsset: filamentModule ? await publishedUrl(page, filamentModule) : undefined };
}
