import { readFile } from "node:fs/promises";
import { expect, type Locator } from "@playwright/test";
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

async function labelBytes(link: Locator, attr: "href" | "src", type: Mime, disposition?: string) {
  const url = required((await link.getAttribute(attr)) ?? undefined, `label ${attr}`);
  const response = await link.page().request.get(url);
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
  await labelBytes(preview, "src", "image/png");
}

export async function expectLabelDownload(link: Locator, filename: string, type: Mime) {
  const bytes = await labelBytes(link, "href", type, `attachment; filename="${filename}"`);
  const [download] = await Promise.all([link.page().waitForEvent("download"), link.click()]);
  expect(download.suggestedFilename()).toBe(filename);
  expect(await readFile(await download.path())).toEqual(bytes);
}

export async function expectPrintPdf(link: Locator, filename: string) {
  await labelBytes(link, "href", "application/pdf", `inline; filename="${filename}"`);
}
