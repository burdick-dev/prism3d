import { expect, type Page, test } from "@playwright/test";
import type { BambuControls, DeveloperMode, PrinterModel } from "../../../apps/printers/web/src/fleet-data/printers";
import { card, controlsPath, listPath, printer, workshopApi } from "./workshop-fixture";

const model: PrinterModel = {
  id: "bambu-a1-mini",
  name: "Bambu Lab A1 mini",
  brand: "Bambu Lab",
  description: "Compact open frame",
  protocol: "bambu",
  drawing: "open-frame",
};

async function openAddBambu(page: Page, mode: Extract<DeveloperMode, "off" | "unverified">) {
  let saved: BambuControls | undefined;
  const commands: unknown[] = [];
  await workshopApi(
    page,
    () =>
      saved === "monitoring_only" || saved === "manual"
        ? [
            printer("atlas", "Atlas", {
              model,
              address: "printer.example",
              job_state: "printing",
              job_progress: 0.62,
              serial: "TEST-PRINTER",
              has_token: true,
              developer_mode: mode,
              bambu_controls: saved,
            }),
          ]
        : [],
    { models: [model] },
  );
  await page.route("**/api/printers/bambu-check", (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    return route.fulfill({ json: { developer_mode: mode } });
  });
  await page.route(listPath, (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    const draft: unknown = route.request().postDataJSON();
    const controls = draft && typeof draft === "object" && "bambu_controls" in draft ? draft.bambu_controls : null;
    if (controls !== "monitoring_only" && controls !== "manual") return route.fulfill({ status: 422 });
    saved = controls;
    return route.fulfill({ status: 201, json: { id: "atlas" } });
  });
  await page.route(controlsPath, (route) => {
    commands.push(route.request().postDataJSON());
    return route.fulfill({ status: 409 });
  });
  await page.goto("/");
  await page.getByRole("button", { name: "Add printer", exact: true }).first().click();
  await page.getByLabel("Printer name").fill("Atlas");
  await page.getByLabel("Address", { exact: true }).fill("printer.example");
  await page.getByLabel("Serial number").fill("TEST-PRINTER");
  await page.getByLabel("LAN access code").fill("fixture-code");
  await page.getByRole("button", { name: "Check connection", exact: true }).click();
  return { commands, savedMode: () => saved };
}

test("Developer Mode off allows monitoring on a phone, without offering manual controls", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { savedMode, commands } = await openAddBambu(page, "off");
  await expect(page.getByRole("heading", { name: "Developer Mode is off" })).toBeFocused();
  await expect(page.getByRole("button", { name: "I checked Developer Mode" })).toHaveCount(0);
  expect(savedMode()).toBeUndefined();
  await page.getByRole("button", { name: "Continue monitoring only" }).click();
  const atlas = card(page, "Atlas");
  await expect(atlas.getByRole("button", { name: "Monitoring only · Developer Mode is off" })).toBeVisible();
  await expect(atlas.getByRole("button", { name: "Pause", exact: true })).toBeDisabled();
  await expect(atlas.getByRole("progressbar", { name: "Job progress" })).toHaveAttribute("aria-valuenow", "62");
  expect(savedMode()).toBe("monitoring_only");
  expect(commands).toEqual([]);
});

test("unverified controls can be saved only after a separate confirmation, without a printer command", async ({
  page,
}) => {
  const { savedMode, commands } = await openAddBambu(page, "unverified");
  await expect(page.getByRole("heading", { name: "Monitoring works" })).toBeFocused();
  await page.getByRole("button", { name: "I checked Developer Mode" }).click();
  const confirm = page.getByRole("checkbox", { name: /I checked on the printer itself/ });
  const save = page.getByRole("button", { name: "Save and allow controls" });
  await expect(confirm).toBeFocused();
  await expect(save).toBeDisabled();
  await confirm.press("Space");
  await expect(save).toBeEnabled();
  expect(savedMode()).toBeUndefined();
  await save.click();
  const atlas = card(page, "Atlas");
  await expect(
    atlas.getByRole("button", { name: "Controls enabled manually · Not verified by Prism3D" }),
  ).toBeVisible();
  await expect(atlas.getByRole("button", { name: "Pause", exact: true })).toBeEnabled();
  expect(savedMode()).toBe("manual");
  expect(commands).toEqual([]);
});
