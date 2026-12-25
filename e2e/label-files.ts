import { buffer } from "node:stream/consumers";
import { type APIResponse, expect, type Locator, type Page } from "@playwright/test";
import { required } from "./required";

type Mime = "image/png" | "application/pdf";

function expectPng(bytes: Buffer) {
  expect(bytes.subarray(0, 16)).toEqual(Buffer.from("89504e470d0a1a0a0000000d49484452", "hex"));
  expect([bytes.readUInt32BE(16), bytes.readUInt32BE(20)]).toEqual([320, 240]);
}

function expectPdf(bytes: Buffer) {
  expect(bytes.subarray(0, 5)).toEqual(Buffer.from("%PDF-"));
  const pdf = bytes.toString("latin1").trimEnd();
  expect(pdf.slice(-5)).toBe("%%EOF");
  // PDF page dimensions are in points. The physical label is 40 × 30 mm.
  const box = Array.from(pdf.matchAll(/\/MediaBox\s*\[([^\]]+)\]/g));
  expect(box).toHaveLength(1);
  const [left, bottom, right, top] = (box[0]?.[1] ?? "").trim().split(/\s+/).map(Number);
  expect([left, bottom]).toEqual([0, 0]);
  expect(right).toBeCloseTo((40 * 72) / 25.4);
  expect(top).toBeCloseTo((30 * 72) / 25.4);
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

export function libraryLabel(page: Page) {
  const card = page.getByRole("region", { name: "Library label" });
  return {
    card,
    preview: card.getByRole("img", { name: "Library label preview" }),
    fileType: card.getByRole("combobox", { name: "File type" }),
    download: card.getByRole("link", { name: "Download" }),
  };
}

export async function expectLabelDownload(link: Locator, filename: string, type: Mime) {
  const page = link.page();
  const href = required((await link.getAttribute("href")) ?? undefined, "the label download URL");
  const url = new URL(href, page.url()).href;
  const served = await labelBytes(await page.request.get(url), type, `attachment; filename="${filename}"`);
  const [download] = await Promise.all([page.waitForEvent("download"), link.click()]);
  expect(download.url()).toBe(url);
  expect(download.suggestedFilename()).toBe(filename);
  const saved = await buffer(await download.createReadStream());
  if (type === "image/png") {
    expect(saved.equals(served), `saved ${filename} matches the served PNG byte-for-byte`).toBe(true);
  } else {
    // The renderer can renumber PDF resources between requests. Check the saved file itself,
    // not byte equality between two independent renders.
    expectPdf(saved);
  }
}

export async function expectPrintPdf(link: Locator, filename: string) {
  const url = required((await link.getAttribute("href")) ?? undefined, "the label print URL");
  await labelBytes(await link.page().request.get(url), "application/pdf", `inline; filename="${filename}"`);
}
