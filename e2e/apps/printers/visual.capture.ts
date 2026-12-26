import { expect, test } from "@playwright/test";
import { capture, fixedWorkshop } from "../../visual";
import { card, printer, workshopApi } from "./workshop-fixture";

fixedWorkshop();

test("capture the fleet with a printing and an idle card", async ({ page }, info) => {
  // No camera or updating stream. Both cards have fixed readings and no device connection.
  await workshopApi(page, () => [
    printer("atlas", "Atlas", { job_state: "printing", job_name: "bracket.gcode", job_progress: 0.62 }),
    printer("luna", "Luna"),
  ]);
  await page.goto("/");
  const printing = card(page, "Atlas");
  const idle = card(page, "Luna");
  for (const article of [printing, idle]) {
    await expect(article.getByRole("heading", { name: "Temperatures" })).toBeVisible();
  }
  await expect(printing.getByRole("progressbar", { name: "Job progress" })).toBeVisible();
  await expect(printing.getByRole("button", { name: "Pause" })).toBeVisible();
  const hideOffline = page.getByRole("checkbox", { name: "Hide offline" });
  await hideOffline.check();
  const root = "apps/printers/web/src/elements";
  const sources = [`${root}/card/card.ts`, `${root}/card/card.css`, "shared/web/document.css"];
  await capture(page, info, "fleet", {
    "printing-card": { locator: printing, sources },
    "idle-card": { locator: idle, sources },
    "printer-name": {
      locator: printing.getByRole("heading", { name: "Atlas" }),
      sources: [`${root}/card/card-menu.ts`, `${root}/card/card.css`],
    },
    search: {
      locator: page.getByRole("textbox", { name: "Find a printer" }),
      sources: [`${root}/fleet/toolbar.ts`, `${root}/fleet/fleet.css`],
    },
    "hide-offline": {
      locator: hideOffline,
      sources: [
        `${root}/fleet/toolbar.ts`,
        "shared/web/document.css",
        "shared/web/checkbox.css",
        "shared/web/checkbox-tick.svg",
      ],
    },
  });
});
