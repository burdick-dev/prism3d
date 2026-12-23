import { readFile } from "node:fs/promises";
import { type APIResponse, expect, type Locator } from "@playwright/test";
import { required } from "./required";

type Mime = "image/png" | "application/pdf";

function expectPng(bytes: Buffer) {
  expect(bytes.subarray(0, 16)).toEqual(Buffer.from("89504e470d0a1a0a0000000d49484452", "hex"));
  expect([bytes.readUInt32BE(16), bytes.readUInt32BE(20)]).toEqual([320, 240]);
}

function expectPdf(bytes: Buffer) {
  expect(bytes.subarray(0, 5)).toEqual(Buffer.from("%PDF-"));
  expect(bytes.toString("latin1").trimEnd().slice(-5)).toBe("%%EOF");
}

async function labelBytes(response: APIResponse, type: Mime, disposition?: string) {
  expect(response.status()).toBe(200);
  expect(response.headers()["content-type"]).toBe(type);
  if (disposition) expect(response.headers()["content-disposition"]).toBe(disposition);
  const bytes = await response.body();
  if (type === "image/png") expectPng(bytes);
  else expectPdf(bytes);
  return bytes;
}

export async function expectLabelPreview(preview: Locator) {
  await expect
    .poll(() => preview.evaluate((image: HTMLImageElement) => [image.naturalWidth, image.naturalHeight]))
    .toEqual([320, 240]);
  const url = required((await preview.getAttribute("src")) ?? undefined, "the label preview URL");
  await labelBytes(await preview.page().request.get(url), "image/png");
}

export async function expectLabelDownload(link: Locator, filename: string, type: Mime) {
  const page = link.page();
  const href = required((await link.getAttribute("href")) ?? undefined, "the label download URL");
  const served = Promise.withResolvers<Buffer>();
  // PDF rendering can produce different byte ordering on separate requests.
  // Compare against this same real response, passed through unchanged.
  await page.route(
    new URL(href, page.url()).href,
    async (route) => {
      try {
        const response = await route.fetch();
        const bytes = await labelBytes(response, type, `attachment; filename="${filename}"`);
        await route.fulfill({ response });
        served.resolve(bytes);
      } catch (error) {
        served.reject(error);
        await route.abort().catch(() => {
          // Chromium may already have closed the route when the assertion failed.
        });
      }
    },
    { times: 1 },
  );
  const [download, bytes] = await Promise.all([page.waitForEvent("download"), served.promise, link.click()]);
  expect(download.suggestedFilename()).toBe(filename);
  expect((await readFile(await download.path())).equals(bytes), `saved ${filename} matches the service response`).toBe(
    true,
  );
}

export async function expectPrintPdf(link: Locator, filename: string) {
  const url = required((await link.getAttribute("href")) ?? undefined, "the label print URL");
  await labelBytes(await link.page().request.get(url), "application/pdf", `inline; filename="${filename}"`);
}
