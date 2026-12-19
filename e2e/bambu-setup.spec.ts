import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const model = {
  id: "bambu-a1-mini",
  name: "Bambu Lab A1 mini",
  protocol: "bambu",
  drawing: "single",
};

async function setupBambu(page: Page, mode: "off" | "unverified") {
  let access: string | undefined;
  const commands: string[] = [];
  await page.route("**/api/printers/events", (route) => route.abort());
  await page.route("**/api/printers/display-preference", (route) => route.fulfill({ status: 404 }));
  await page.route("**/api/printer-models", (route) => route.fulfill({ json: [model] }));
  await page.route("**/api/printers/bambu-check", (route) => route.fulfill({ json: { developer_mode: mode } }));
  await page.route("**/api/printers", (route) => {
    if (route.request().method() === "POST") {
      access = route.request().postDataJSON().bambu_controls;
      return route.fulfill({ status: 201, json: { id: "atlas" } });
    }
    return route.fulfill({
      json: access
        ? [
            {
              id: "atlas",
              name: "Atlas",
              address: "printer.example",
              model,
              status: "connected",
              job_state: "printing",
              job_progress: 0.62,
              bed_temp: 55,
              toolheads: [],
              light_on: false,
              developer_mode: mode,
              bambu_controls: access,
            },
          ]
        : [],
    });
  });
  await page.route("**/api/printers/*/controls", async (route) => {
    commands.push(route.request().postDataJSON().control);
    await route.fulfill({ status: 409 });
  });
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  // With only one protocol in the sandbox model catalog, Bambu is selected by default.
  await page.getByLabel("Printer name").fill("Atlas");
  await page.getByLabel("Address", { exact: true }).fill("printer.example");
  await page.getByLabel("Serial number").fill("TEST-PRINTER");
  await page.getByLabel("LAN access code").fill("fixture-code");
  await page.getByRole("button", { name: "Check connection", exact: true }).click();
  return { commands, savedAccess: () => access };
}

test("a phone user can save a Bambu printer for monitoring when it reports Developer Mode off", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { commands, savedAccess } = await setupBambu(page, "off");
  await expect(page.getByRole("heading", { name: "Developer Mode is off" })).toBeFocused();
  await expect(page.getByRole("button", { name: "I checked Developer Mode" })).toHaveCount(0);
  expect(savedAccess()).toBeUndefined();
  await page.getByRole("button", { name: "Continue monitoring only" }).click();
  const saved = page.getByRole("button", { name: "Monitoring only · Developer Mode is off" });
  await expect(saved).toBeVisible();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeDisabled();
  await expect(page.getByText("62%")).toBeVisible();
  expect(savedAccess()).toBe("monitoring_only");
  expect(commands).toEqual([]);
});

test("manually allowing controls requires an explicit confirmation, without sending a command", async ({ page }) => {
  const { commands, savedAccess } = await setupBambu(page, "unverified");
  await expect(page.getByRole("heading", { name: "Monitoring works" })).toBeFocused();
  await page.getByRole("button", { name: "I checked Developer Mode" }).click();
  const confirm = page.getByRole("checkbox", { name: /I checked on the printer itself/ });
  const save = page.getByRole("button", { name: "Save and allow controls" });
  await expect(confirm).toBeFocused();
  await expect(save).toBeDisabled();
  await confirm.press("Space");
  await expect(save).toBeEnabled();
  expect(savedAccess()).toBeUndefined();
  await save.click();
  await expect(page.getByRole("button", { name: "Controls enabled manually · Not verified by Prism3D" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeEnabled();
  expect(savedAccess()).toBe("manual");
  expect(commands).toEqual([]);
});
