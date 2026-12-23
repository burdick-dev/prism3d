import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, within } from "@testing-library/dom";
import { placeForTest } from "../../../__tests__/fixture";
import { focusLabelCard, type LabelOf } from "../../../label-card";
import { element } from "../label-card";

afterEach(() => document.body.replaceChildren());

const LABELS = "/api/filament/labels";
const choice = (name: string) => screen.getByRole<HTMLSelectElement>("combobox", { name });
const href = (name: string) => screen.getByRole("link", { name }).getAttribute("href");
const preview = (title: string) => screen.getByRole("img", { name: `${title} preview` }).getAttribute("src");

async function mount(of: LabelOf, revision = 0) {
  const card = await placeForTest("filament-label-card", (node) => {
    if (node instanceof element) Object.assign(node, { of, revision });
  });
  if (!(card instanceof element)) throw new Error("Missing label card");
  await card.updateComplete;
  return card;
}

test("a spool's library label shows its preview and opens or saves the label with the chosen slots", async () => {
  const card = await mount({ spool: "K7Q2M" }, 2);
  expect(["File type", "RGB", "Slot 1", "Slot 2", "Slot 3", "Slot 4"].map((name) => choice(name).value)).toEqual([
    "png",
    "hex",
    "nozzle",
    "bed",
    "dry",
    "chamber",
  ]);
  expect(preview("Library label")).toBe(
    `${LABELS}/spools/K7Q2M.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber&v=2`,
  );
  fireEvent.change(choice("File type"), { target: { value: "pdf" } });
  fireEvent.change(choice("RGB"), { target: { value: "none" } });
  expect(within(choice("Slot 4")).getByRole("option", { name: "Home" }).getAttribute("value")).toBe("home");
  expect(within(choice("Slot 4")).queryByRole("option", { name: "Net" })).toBeNull();
  fireEvent.change(choice("Slot 4"), { target: { value: "max_flow" } });
  await card.updateComplete;
  const options = "?rgb=none&slot1=nozzle&slot2=bed&slot3=dry&slot4=max_flow";
  expect(href("View")).toBe(`${LABELS}/spools/K7Q2M.pdf${options}`);
  expect(screen.getByRole("link", { name: "View" }).getAttribute("target")).toBe("_blank");
  expect(href("Download")).toBe(`${LABELS}/spools/K7Q2M.pdf${options}&download=`);
  expect(preview("Library label")).toBe(`${LABELS}/spools/K7Q2M.png${options}&v=2`);
  focusLabelCard(document.body);
  expect(document.activeElement).toBe(choice("File type"));
});

test("weighing draws the label preview again, keeping the chosen slots", async () => {
  const card = await mount({ spool: "K7Q2M" }, 2);
  fireEvent.change(choice("Slot 1"), { target: { value: "td" } });
  await card.updateComplete;
  card.of = { spool: "K7Q2M" };
  card.revision = 3;
  await card.updateComplete;
  expect(preview("Library label")).toBe(
    `${LABELS}/spools/K7Q2M.png?rgb=hex&slot1=td&slot2=bed&slot3=dry&slot4=chamber&v=3`,
  );
  expect(choice("Slot 1").value).toBe("td");
});

test("a color's catalog label prints its catalog values and offers no home", async () => {
  await mount({ color: "polyterra-black" });
  expect(["Slot 1", "Slot 2", "Slot 3", "Slot 4"].map((name) => choice(name).value)).toEqual([
    "nozzle",
    "bed",
    "dry",
    "td",
  ]);
  expect(within(choice("Slot 4")).queryByRole("option", { name: "Home" })).toBeNull();
  expect(within(choice("Slot 4")).queryByRole("option", { name: "Net" })).toBeNull();
  expect(href("View")).toBe(`${LABELS}/colors/polyterra-black.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=td`);
});
