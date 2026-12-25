import type { Locator, Page } from "@playwright/test";
import { importBranchedClip, openClipRevisionMap } from "./projects-owner-files";

/** Prepare the phone illustration for Projects Help in the signed-in workshop. */
export async function captureRevisionMap(page: Page): Promise<Locator> {
  await importBranchedClip(page);
  const map = await openClipRevisionMap(page);
  await page.evaluate(() => document.fonts.ready);
  return map;
}
