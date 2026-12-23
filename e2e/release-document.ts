import type { Page } from "@playwright/test";
import { type ReleaseManifest, releaseManifestId } from "../host/web/src/release-manifest";

export async function publishedUrl(page: Page, specifier: string) {
  const map = await page.locator('script[type="importmap"]').textContent();
  const url: unknown = JSON.parse(map ?? "{}").imports?.[specifier];
  if (typeof url !== "string") throw new Error(`No URL mapped for ${specifier}`);
  return url;
}

/** Read the deployment's published app set, not service availability. */
export async function releaseManifest(page: Page): Promise<ReleaseManifest> {
  const text = await page.locator(`script#${releaseManifestId}`).textContent();
  if (!text) throw new Error("The release document did not publish its app manifest");
  return JSON.parse(text) as ReleaseManifest;
}
