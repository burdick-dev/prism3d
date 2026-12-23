import { expect, test } from "bun:test";
import { mount, placeForTest, screen, within } from "../../../__tests__/fixture";
import { listed, shelf } from "../../../my-spools/__tests__/fixtures";

const filament = "polymaker-polyterra-pla";
const SHELF = "GET /api/filament/spools";

test("filament and color stock cards share one shelf read but show their own stock", async () => {
  const pending = Promise.withResolvers<{ body: unknown }>();
  let reads = 0;
  await mount(
    "filament-your-spools",
    {
      [SHELF]: () => {
        reads++;
        return pending.promise;
      },
    },
    { attributes: { "filament-id": filament } },
  );
  await placeForTest("filament-your-spools", (node) => {
    node.setAttribute("filament-id", filament);
    node.setAttribute("color-id", "black");
    node.setAttribute("heading", "Your spools of this color");
  });
  pending.resolve({ body: shelf });
  const all = within(await screen.findByRole("region", { name: "Your spools" }));
  const color = within(await screen.findByRole("region", { name: "Your spools of this color" }));
  expect(all.getAllByRole("listitem")).toHaveLength(2);
  expect(color.getAllByRole("listitem")).toHaveLength(1);
  expect(color.getByRole("link", { name: "Black" }).getAttribute("href")).toBe("/filament/spools/B3XR9");
  expect(reads).toBe(1);
});

test("a changed color is filtered even when the shared shelf answer was started under the old color", async () => {
  const pending = Promise.withResolvers<{ body: unknown }>();
  const { element } = await mount(
    "filament-your-spools",
    { [SHELF]: () => pending.promise },
    {
      attributes: { "filament-id": filament, "color-id": "black" },
    },
  );
  element.setAttribute("color-id", "new");
  const groups = shelf.groups.map((group) => ({ ...group, spools: [...group.spools, listed("XXYQQ", "New")] }));
  pending.resolve({ body: { ...shelf, groups } });
  const stock = within(await screen.findByRole("region", { name: "Your spools" }));
  expect(stock.getByRole("link", { name: "New" }).getAttribute("href")).toBe("/filament/spools/XXYQQ");
  expect(stock.queryByRole("link", { name: "Black" })).toBeNull();
});
