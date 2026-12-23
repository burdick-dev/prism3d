import { expect, test } from "bun:test";
import { open, screen, within } from "../../../__tests__/fixture";
import { archived, shelf } from "../../../my-spools/__tests__/fixtures";
import { usedUpLine } from "../../../my-spools/used-up";

test("on a phone, it says in fewer words that used-up spools are kept", async () => {
  await open(
    "/filament/spools?used=true",
    {
      "GET /api/filament/spools": { body: shelf },
      "GET /api/filament/spools/used-up": { body: { spools: [archived] } },
    },
    { narrow: true },
  );
  const used = within(await screen.findByRole("region", { name: "Used up" }));
  expect(used.getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe("/filament/spools/J9KDS");
  expect(usedUpLine(archived, true)).toBe("Polymaker PolyTerra PLA · Nov 28 · $19.99");
});

test("on a wider window, it says so in full", async () => {
  await open(
    "/filament/spools?used=true",
    {
      "GET /api/filament/spools": { body: shelf },
      "GET /api/filament/spools/used-up": { body: { spools: [archived] } },
    },
    { narrow: false },
  );
  const used = within(await screen.findByRole("region", { name: "Used up" }));
  expect(used.getByRole("link", { name: "Aqua Blue" }).getAttribute("href")).toBe("/filament/spools/J9KDS");
  expect(usedUpLine(archived, false)).toBe("Polymaker PolyTerra PLA · used up Nov 28 · $19.99");
});
