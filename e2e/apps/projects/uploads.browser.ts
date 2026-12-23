import { expect } from "@playwright/test";
import type { PrintUpload } from "../../../web/src/projects/data/print-uploads";
import { importHeaders, test } from "./fixtures";

const artifacts = "/api/projects/artifacts";
const upload: PrintUpload = {
  id: "bench-hook-plate",
  uploaded_at: "2026-04-03T13:12:11Z",
  original: { file_name: "bench-hook.gcode", sha256: "b".repeat(64) },
  state: "unused",
  reasons: [],
  removes_at: "2026-05-03T13:12:11Z",
};

test("a discarded print-upload bookmark can be recovered and pinned without another app", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.clock.setFixedTime(new Date("2026-04-04T12:00:00Z"));
  let current = upload;
  await page.route(`**${artifacts}`, (route) =>
    route.request().method() === "GET"
      ? route.fulfill({ headers: importHeaders, json: { artifacts: [current] } })
      : route.fallback(),
  );
  await page.route(`**${artifacts}/bench-hook-plate/retention`, (route) => {
    if (route.request().method() !== "PUT") return route.fallback();
    const change: unknown = route.request().postDataJSON();
    if (typeof change !== "object" || change === null || !("discarded" in change)) {
      return route.fulfill({ status: 422 });
    }
    if (change.discarded === true && current.state === "unused") {
      current = { ...upload, state: "discarded", removes_at: "2026-04-11T12:00:00Z" };
    } else if (change.discarded === false && current.state === "discarded") {
      current = { ...upload, removes_at: "2026-05-04T12:00:00Z" };
    } else {
      return route.fulfill({ status: 409 });
    }
    return route.fulfill({ status: 204 });
  });
  await page.route(`**${artifacts}/bench-hook-plate/pin`, (route) => {
    if (route.request().method() !== "PUT") return route.fallback();
    const change: unknown = route.request().postDataJSON();
    if (typeof change !== "object" || change === null || !("pinned" in change) || change.pinned !== true) {
      return route.fulfill({ status: 422 });
    }
    current = { ...upload, state: "kept", reasons: ["pinned"], removes_at: null };
    return route.fulfill({ status: 204 });
  });
  await page.goto("/workspace");
  await page.getByRole("link", { name: "Print uploads", exact: true }).click();
  const row = page
    .getByRole("region", { name: "Uploads", exact: true })
    .getByRole("link", { name: "bench-hook.gcode" });
  await row.click();
  const discard = page.getByRole("button", { name: "Discard", exact: true });
  await discard.click();
  await expect(page.getByRole("heading", { name: "Discard this upload?" })).toBeFocused();
  await discard.click();
  const recover = page.getByRole("button", { name: "Recover", exact: true });
  await expect(recover).toBeEnabled();

  await page.reload();
  await expect(page).toHaveURL("/workspace/uploads/bench-hook-plate");
  await recover.click();
  await page.getByRole("button", { name: "Pin", exact: true }).click();
  await expect(page.getByRole("button", { name: "Unpin", exact: true })).toBeEnabled();
  await expect(discard).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.getByRole("link", { name: "Print uploads", exact: true }).click();
  await expect(row).toBeVisible();
});
