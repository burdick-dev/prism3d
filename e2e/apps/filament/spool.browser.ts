import { expect, test } from "@playwright/test";
import { charcoalPage } from "../../../apps/filament/web/src/catalog/__tests__/fixtures";
import type { NewSpools } from "../../../apps/filament/web/src/data/add-spools";
import { placementHeader, stalePlacement } from "../../../apps/filament/web/src/data/placement-review";
import type { PrinterSlot } from "../../../apps/filament/web/src/data/printer-slot";
import type { RfidTag, UnlinkedSlot } from "../../../apps/filament/web/src/data/rfid-tags";
import type { Weighing } from "../../../apps/filament/web/src/data/spool-changes";
import { expectBody, fixture, json } from "./api";
import { librarySpool, stockWith } from "./stock";

const spool = "/filament/spools/K7Q2M";
const printersCapability = "?printers=api";
const review = "195b4898-fb2b-48d9-8f9c-ad98dbbec2a7";

test("a scanned spool code opens its spool and the label controls select the PDF download", async ({
  context,
  page,
}) => {
  await fixture(context, {
    [`GET /api${spool}`]: json(librarySpool),
    "GET /api/filament/catalog/colors/polyterra-black": json(charcoalPage),
    "GET /api/filament/spools": json(stockWith([librarySpool])),
  });
  await page.goto("/filament/s/k7q2m");
  await expect(page).toHaveURL(spool);
  await expect(page.getByLabel("Spool code")).toHaveAttribute("value", "K7Q2M");
  const label = page.getByRole("region", { name: "Library label" });
  await expect(label.getByRole("img", { name: "Library label preview" })).toHaveAttribute(
    "src",
    "/api/filament/labels/spools/K7Q2M.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber&v=0",
  );
  const format = label.getByRole("combobox", { name: "File type" });
  await page.getByRole("button", { name: "Print label", exact: true }).click();
  await expect(format).toBeFocused();
  await format.selectOption("PDF");
  const download = label.getByRole("link", { name: "Download" });
  await expect(download).toHaveAttribute(
    "href",
    "/api/filament/labels/spools/K7Q2M.pdf?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber&download=",
  );
  await expect(download).toHaveAttribute("download", "");

  await page.goto("/filament/catalog/colors/polyterra-black");
  await expect(page.getByRole("img", { name: "Catalog label preview" })).toHaveAttribute(
    "src",
    "/api/filament/labels/colors/polyterra-black.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=td&v=0",
  );
  await page.getByRole("button", { name: "Print label", exact: true }).click();
  await expect(
    page.getByRole("region", { name: "Catalog label" }).getByRole("combobox", { name: "File type" }),
  ).toBeFocused();
});

test("saving a weighing updates the remaining weight in the landed spool element", async ({ context, page }) => {
  let current = librarySpool;
  await fixture(context, {
    [`GET /api${spool}`]: (route) => route.fulfill({ json: current }),
    [`POST /api${spool}/weight`]: (route, request) => {
      expectBody<Weighing>(request, { remaining_grams: 640 });
      current = { ...librarySpool, remaining_grams: 640 };
      return route.fulfill({ json: current });
    },
  });
  await page.goto(spool);
  const left = page.getByRole("region", { name: "Weight" }).getByLabel("Remaining weight");
  await expect(left).toHaveAttribute("value", "1000");
  const weigh = page.getByRole("form", { name: "Update weight" });
  await weigh.getByLabel("What is left").fill("640");
  await weigh.getByRole("button", { name: "Save" }).click();
  await expect(left).toHaveAttribute("value", "640");
  await expect(page.getByRole("region", { name: "History" })).toHaveCount(0);
});

const seenSlot: UnlinkedSlot = {
  printer: "00000000-0000-4000-8000-0000000000e2",
  unit_id: 0,
  slot: 3,
  holder: null,
  kind: "bambu_rfid",
  value: "A1B2C3D4E5F60718293A4B5C6D7E8F90",
  place: "Fixture AMS A",
  position: 3,
  filament: "Orange PLA",
  brand: "Fixture Filament",
  placement_review: review,
};

const staleSlot = {
  code: stalePlacement,
  error: "The tag is no longer read in that slot.",
};

test("Add from slot keeps the reading and leaves the form open when the tag is stale", async ({ context, page }) => {
  const reading: PrinterSlot = {
    spool: null,
    color: { filament_id: "polymaker-polyterra-pla", color_id: "polyterra-black" },
    place: { code: "AM6", name: "Fixture AMS A", position: 3 },
    placement_review: review,
  };
  const tag = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
  await fixture(context, {
    "GET /api/filament/printer-slot": json(reading),
    "GET /api/filament/spools/untagged": json({ spools: [] }),
    "POST /api/filament/spools": (route, request) => {
      expect(request.headers()[placementHeader.toLowerCase()]).toBe(review);
      expectBody<NewSpools>(request, {
        remaining_weight_grams: 800,
        place: "AM6",
        position: 3,
        rfid_tag: {
          kind: "bambu_rfid",
          value: tag,
          printer: "00000000-0000-4000-8000-0000000000e2",
          unit_id: 0,
          slot: 3,
        },
      });
      return route.fulfill({ status: 409, json: staleSlot });
    },
  });
  const slot = new URLSearchParams({
    printers: "api",
    printer: "00000000-0000-4000-8000-0000000000e2",
    unit_id: "0",
    unit: "AMS 1",
    slot: "3",
    tag_kind: "bambu_rfid",
    tag,
    brand: "Polymaker",
    product: "PolyTerra PLA",
    material: "PLA",
    color: "#1B1B1B",
    remaining: "80",
  });
  const path = `/filament/spools/new?${slot}`;
  await page.goto(path);
  const rfid = page.getByRole("textbox", { name: "RFID tag" });
  await expect(rfid).toHaveValue(tag);
  await expect(page.getByRole("textbox", { name: "Remaining now" })).toHaveValue("800 g");
  const place = page.getByRole("textbox", { name: "Place" });
  await expect(place).toHaveValue("Fixture AMS A › Position 3");
  await expect(place).not.toBeEditable();
  const save = page.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await expect(page.getByRole("alert")).toHaveAttribute("data-error", stalePlacement);
  await expect(page).toHaveURL(path);
  await expect(rfid).toHaveValue(tag);
  await expect(save).toBeDisabled();
});

test("the RFID dialog ignores Escape while linking and can close after a stale slot is refused", async ({
  context,
  page,
}) => {
  const held = Promise.withResolvers<void>();
  await fixture(context, {
    [`GET /api${spool}`]: json(librarySpool),
    "GET /api/filament/rfid-tags/unlinked": json({ slots: [seenSlot] }),
    [`POST /api${spool}/rfid-tag`]: async (route, request) => {
      expect(request.headers()[placementHeader.toLowerCase()]).toBe(review);
      expectBody<RfidTag>(request, {
        kind: "bambu_rfid",
        value: "A1B2C3D4E5F60718293A4B5C6D7E8F90",
        printer: "00000000-0000-4000-8000-0000000000e2",
        unit_id: 0,
        slot: 3,
      });
      await held.promise;
      await route.fulfill({ status: 409, json: staleSlot });
    },
  });
  await page.goto(`${spool}${printersCapability}`);
  await page.getByRole("region", { name: "Tags" }).getByRole("button", { name: "Link from slot…" }).click();
  const dialog = page.getByRole("dialog", { name: "Link an RFID tag" });
  try {
    await dialog.getByRole("button", { name: "Link Fixture AMS A · Position 3" }).click();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(dialog).toBeVisible();
  } finally {
    held.resolve();
  }
  await expect(dialog.getByRole("alert")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeEnabled();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(
    page.getByRole("region", { name: "Tags" }).getByRole("button", { name: "Link from slot…" }),
  ).toBeVisible();
});

test("an empty RFID slot list offers no choice and can be dismissed", async ({ context, page }) => {
  const held = Promise.withResolvers<void>();
  await fixture(context, {
    [`GET /api${spool}`]: json(librarySpool),
    "GET /api/filament/rfid-tags/unlinked": async (route) => {
      await held.promise;
      await route.fulfill({ json: { slots: [] } satisfies { slots: UnlinkedSlot[] } });
    },
  });
  await page.goto(`${spool}${printersCapability}`);
  const tags = page.getByRole("region", { name: "Tags" });
  await tags.getByRole("button", { name: "Link from slot…" }).click();
  const dialog = page.getByRole("dialog", { name: "Link an RFID tag" });
  const loading = dialog.getByRole("status", { name: "Loading" });
  try {
    await expect(loading).toBeVisible();
  } finally {
    held.resolve();
  }
  await expect(loading).toBeHidden();
  await expect(dialog.getByRole("listitem")).toHaveCount(0);
  await expect(dialog.getByRole("alert")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeHidden();
});
