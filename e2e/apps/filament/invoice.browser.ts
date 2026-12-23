import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import type { InvoiceLine, InvoiceProblem, InvoiceReview } from "../../../apps/filament/web/src/data/invoice";
import { emptyStock, fixture, json } from "./api";

const line: InvoiceLine = {
  name: "Fixture PLA",
  detail: null,
  sku: null,
  quantity: 1,
  pack: 1,
  spools: 1,
  total: 20,
  price_each: 20,
  gift: false,
  bought_as: "spool",
  net_grams: 1000,
  color: null,
  code: null,
  match: { kind: "unmatched", candidates: [] },
};

test("the browser uploads the original order email and renders its dry-run review", async ({ context, page }) => {
  const email = await readFile(
    new URL("../../../crates/filament/tests/fixtures/invoices/bambu-us-order.eml", import.meta.url),
  );
  const review: InvoiceReview = {
    vendor: "bambu_lab",
    order: { seller: "Bambu Lab", order_number: "us000000000000000001", bought_on: "2026-12-13", currency: "USD" },
    lines: ["PLA Basic", "PLA Matte", "PLA Tough", "PETG Basic"].map((name) => ({ ...line, name })),
    spools: 4,
    total: 80,
    repeat: null,
  };
  await fixture(context, {
    "GET /api/filament/spools": json(emptyStock),
    "GET /api/ai/models/invoice": json({ preferred: null, backup: null }),
    "POST /api/filament/invoices/review": (route, request) => {
      expect(request.headers()["content-type"]).toBe("application/octet-stream");
      expect(request.postDataBuffer()).toEqual(email);
      return route.fulfill({ json: review });
    },
  });
  await page.goto("/filament/spools");
  await page.getByRole("link", { name: "Add a spool", exact: true }).click();
  await page.getByRole("link", { name: /^Add from invoice/ }).click();
  await expect(page).toHaveURL("/filament/invoice");
  await page.getByLabel("Choose file").setInputFiles({ name: "order.eml", mimeType: "message/rfc822", buffer: email });
  await expect(page.getByRole("heading", { level: 1, name: "Review purchase" })).toBeVisible();
  const lines = page.getByRole("region", { name: "Bambu Lab parser · No AI · order.eml" });
  await expect(lines.getByRole("article")).toHaveCount(4);
  await expect(
    page.getByRole("region", { name: "Order details" }).getByText("us000000000000000001", { exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Choose arrival" })).toBeEnabled();
});

test("a photo with no configured provider offers its Settings destination without mounting Settings", async ({
  context,
  page,
}) => {
  const photo = Buffer.from("invented receipt photo");
  await fixture(context, {
    "GET /api/ai/models/invoice": json({ preferred: null, backup: null }),
    "POST /api/filament/invoices/review": (route, request) => {
      expect(request.headers()["content-type"]).toBe("application/octet-stream");
      expect(request.postDataBuffer()).toEqual(photo);
      const failure: InvoiceProblem = { code: "no_parser", kind: "image", error: "Needs a model." };
      return route.fulfill({ status: 422, json: failure });
    },
    "POST /api/ai/invoices/read": (route, request, url) => {
      expect(url.searchParams.get("model")).toBe("preferred");
      expect(request.postDataBuffer()).toEqual(photo);
      return route.fulfill({ status: 409, json: { code: "no_model" } });
    },
    "GET /api/ai/providers": json({ providers: [], keeps_keys: false }),
  });
  await page.goto("/filament/invoice");
  await expect(page.getByRole("link", { name: "Choose a model" })).toHaveAttribute(
    "href",
    "/settings?category=filament",
  );
  await page.getByLabel("Choose file").setInputFiles({ name: "receipt.png", mimeType: "image/png", buffer: photo });
  await expect(page.getByRole("heading", { level: 1, name: "A provider is needed" })).toBeVisible();
  const refusal = page.getByRole("region", { name: "No file sent to AI" });
  await expect(refusal.getByRole("alert")).toHaveAttribute("data-error", "no_provider");
  const connect = page.getByRole("link", { name: "Connect a provider" });
  await expect(connect).toHaveAttribute("href", "/settings#ai-providers");
  await expect(page.getByRole("button", { name: "Choose another file" })).toBeVisible();
  await expect(page.getByRole("region", { name: "AI providers" })).toHaveCount(0);

  await page.getByRole("button", { name: "Choose another file" }).click();
  await expect(page.getByRole("group", { name: "Invoice file" })).toBeVisible();
});
