import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { test } from "@playwright/test";
import { signIn } from "./sign-in";
import { captureLibraryLabel } from "./site.capture.label";
import { captureProduct } from "./site.capture.product";
import { captureRevisionMap } from "./site.capture.revisions";

// Seed stock before creating the label spool. Keep the fixed product clock in its own context.
test("capture the product page and Help from the packaged workshop", async ({ page, browser }, info) => {
  const output = info.project.outputDir;
  await test.step("Product and Printers Help", async () => {
    const product = await browser.newPage();
    try {
      await signIn(product);
      await mkdir(join(output, "product"), { recursive: true });
      await captureProduct(product, join(output, "product"));
    } finally {
      await product.close();
    }
  });
  await signIn(page);
  await test.step("Filament Help", async () => {
    const card = await captureLibraryLabel(page);
    await card.screenshot({ path: join(output, "library-label.png"), animations: "disabled" });
  });
  await test.step("Projects Help", async () => {
    const map = await captureRevisionMap(page);
    await map.screenshot({ path: join(output, "revision-map.png"), animations: "disabled" });
  });
});
