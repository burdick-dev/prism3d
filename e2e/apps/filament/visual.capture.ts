import { expect, test } from "@playwright/test";
import { shelf } from "../../../apps/filament/web/src/my-spools/__tests__/fixtures";
import { capture, fixedWorkshop } from "../../visual";
import { fixture, json } from "./api";

fixedWorkshop();

test("capture My Spools with stocked and running-low rows", async ({ context, page }, info) => {
  await fixture(context, { "GET /api/filament/spools": json(shelf) });
  await page.goto("/filament/spools");
  const group = page.getByRole("region", { name: "Polymaker PolyTerra PLA" });
  await expect(group.getByRole("listitem")).toHaveCount(2);
  await expect(page.getByRole("link", { name: "Prusa Orange" })).toBeVisible();
  const sources = [
    "apps/filament/web/src/my-spools/group.ts",
    "apps/filament/web/src/my-spools/cards.css",
    "apps/filament/web/src/link.ts",
    "shared/web/chip.css",
    "shared/web/links.css",
  ];
  const row = (name: string) => group.getByRole("listitem").filter({ has: page.getByRole("link", { name }) });
  await capture(page, info, "my-spools", {
    "spool-group": { locator: group, sources },
    "group-title": { locator: group.getByRole("heading"), sources },
    "mounted-row": { locator: row("Aqua Blue"), sources },
    "running-low-row": { locator: row("Black"), sources },
  });
});
