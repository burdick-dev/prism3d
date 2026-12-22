import { expect, test } from "@playwright/test";

test("the built sample loads its own module only after placement and stylesheet load", async ({ page }) => {
  const assets = new Set<string>();
  page.on("request", (request) => assets.add(new URL(request.url()).pathname));
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route("**/sample-record.css", async (route) => {
    await held;
    await route.continue();
  });
  await page.goto("/");
  const place = page.getByRole("button", { name: "Show sample-record" });
  expect(assets.has("/elements/sample-record.css")).toBe(false);
  expect(assets.has("/elements/sample-record.js")).toBe(false);
  expect(assets.has("/lit.js")).toBe(false);

  const styleRequest = page.waitForRequest("**/sample-record.css");
  await place.click();
  await styleRequest;
  try {
    expect(assets.has("/elements/sample-record.js")).toBe(false);
  } finally {
    release();
  }

  await expect(page.getByRole("heading", { name: "Demo record" })).toBeVisible();
  const select = page.getByRole("button", { name: "Select sample" });
  await expect(select).toHaveCSS("background-color", "rgb(46, 52, 64)");
  await expect(place).not.toHaveCSS("background-color", "rgb(46, 52, 64)");
  expect(assets.has("/elements/sample-record.js")).toBe(true);
  expect(assets.has("/lit.js")).toBe(true);
});

for (const asset of ["sample-record.css", "sample-record.js"]) {
  test(`a missing ${asset} leaves the host usable and reload recovers`, async ({ page }) => {
    await page.route(`**/${asset}`, (route) => route.abort(), { times: 1 });
    await page.goto("/");
    await page.getByRole("button", { name: "Show sample-record" }).click();
    await expect(page.getByRole("alert")).toBeVisible();
    await expect(page.getByRole("heading", { name: "Prism3D sample" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Demo record" })).toHaveCount(0);

    await page.reload();
    await page.getByRole("button", { name: "Show sample-record" }).click();
    await expect(page.getByRole("heading", { name: "Demo record" })).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
  });
}

test("placing another instance reuses the registered element and stylesheet", async ({ page }) => {
  await page.goto("/");
  const show = page.getByRole("button", { name: "Show sample-record" });
  await show.click();
  await expect(page.getByRole("heading", { name: "Demo record" })).toBeVisible();
  await show.click();
  await expect(page.getByRole("heading", { name: "Demo record" })).toHaveCount(2);
  // A duplicate link is an observable document resource, even when the browser caches its bytes.
  expect(
    await page.evaluate(
      () =>
        Array.from(document.styleSheets).filter((sheet) => {
          return sheet.href && new URL(sheet.href).pathname === "/elements/sample-record.css";
        }).length,
    ),
  ).toBe(1);
});

for (const mode of ["open", "closed"]) {
  test(`the bare host prevents a published element from attaching shadow DOM with mode ${mode}`, async ({ page }) => {
    await page.route("**/elements/sample-record.js", (route) =>
      route.fulfill({
        contentType: "text/javascript",
        body: `export class element extends HTMLElement {
          connectedCallback() {
            const result = document.createElement("output");
            try {
              HTMLElement.prototype.attachShadow.call(this, { mode: "${mode}" });
              result.dataset.outcome = "attached";
            } catch (error) {
              result.dataset.outcome = error.name;
            }
            this.append(result);
          }
        }`,
      }),
    );
    await page.goto("/");
    await page.getByRole("button", { name: "Show sample-record" }).click();
    await expect(page.getByRole("status")).toHaveAttribute("data-outcome", "NotSupportedError");
  });
}
