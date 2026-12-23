import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { PrinterSlot } from "../data/printer-slot";
import type { UnlinkedSlot, UntaggedSpool } from "../data/rfid-tags";
import type { Spool, SpoolTag } from "../data/spools";
import { charcoalPage, polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/K7Q2M";
const TAG = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const amsReview = "4505c4b5-65a9-4ff1-9dbf-264a94c51760";
const holderReview = "4dba3d53-b0ef-4f37-9e09-b33238f078fd";
const nfcOnly: Spool = { ...spool12, tags: spool12.tags.filter((tag) => tag.kind === "nfc") };

const slots: UnlinkedSlot[] = [
  {
    printer: "printer-1",
    unit_id: 0,
    slot: 3,
    holder: null,
    kind: "bambu_rfid",
    value: TAG,
    place: "h3c A",
    placed: "G7QXA",
    position: 3,
    filament: "Orange PLA Basic",
    brand: "Bambu Lab",
    placement_review: amsReview,
  },
  {
    printer: "printer-1",
    unit_id: null,
    slot: null,
    holder: "external:255",
    kind: "bambu_rfid",
    value: "0718293A4B5C6D7E",
    place: "h3c External right",
    position: null,
    filament: "Jade White PLA Basic",
    brand: "Bambu Lab",
    placement_review: holderReview,
  },
];

const rfid: SpoolTag = {
  id: "rfid",
  kind: "bambu_rfid",
  value: TAG,
  added_at: "2026-12-13T10:00:00Z",
  released_at: null,
};

const card = () => screen.getByRole("region", { name: "Tags" });
const rows = () =>
  within(card())
    .getAllByRole("listitem")
    .map((row) => row.textContent);

async function openSpool(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  const api = fakeApi({
    [`GET ${PATH}`]: { body: spool },
    "GET /api/filament/rfid-tags/unlinked": { body: { slots } },
    ...routes,
  });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return { api, user: userEvent.setup() };
}

describe("a spool's RFID tag", () => {
  test("Remove takes an RFID tag off, and the spool can link one from a slot again", async () => {
    const { api, user } = await openSpool(spool12, { [`DELETE ${PATH}/tags/rfid`]: { body: nfcOnly } });

    await user.click(within(card()).getByRole("button", { name: `Remove RFID tag ${spool12.tags[0]?.value}` }));

    expect(api.sent("DELETE", `${PATH}/tags/rfid`)).toHaveLength(1);
    expect(rows()).toEqual([
      "QR labelOpens this spoolK7Q2M",
      "RFID tagNone yetLink from slot…",
      "NFC tag04:A2:5B:7C:91:3E:80Remove",
    ]);
  });

  test("Link from slot lists the slots whose tag no spool has, and links the one picked", async () => {
    const linked: Spool = { ...nfcOnly, tags: [rfid, ...nfcOnly.tags] };
    let refuse = true;
    const { api, user } = await openSpool(nfcOnly, {
      [`POST ${PATH}/rfid-tag`]: () =>
        refuse
          ? { status: 409, body: { error: "The printer does not read that RFID tag in that slot now." } }
          : { body: linked },
    });

    await user.click(within(card()).getByRole("button", { name: "Link from slot…" }));
    const dialog = screen.getByRole("dialog", { name: "Link an RFID tag" });
    const choices = await within(dialog).findAllByRole("listitem");
    expect(choices.map((choice) => choice.textContent)).toEqual([
      "h3c A · Position 3Orange PLA Basic · Bambu LabPlacing a different spool moves G7QXA to Holding.Link",
      "h3c External rightJade White PLA Basic · Bambu LabLink",
    ]);

    await user.click(within(dialog).getByRole("button", { name: "Link h3c A · Position 3" }));
    expect(await within(dialog).findByText("The printer does not read that RFID tag in that slot now.")).toBeTruthy();

    refuse = false;
    await user.click(within(dialog).getByRole("button", { name: "Link h3c A · Position 3" }));

    expect(await screen.findByText("Tag A1B2…8F90 · from the AMS")).toBeTruthy();
    expect(screen.queryByRole("dialog", { name: "Link an RFID tag" })).toBeNull();
    const request = api.sent("POST", `${PATH}/rfid-tag`).at(-1);
    expect(request?.headers.get("X-Filament-Placement-Review")).toBe(amsReview);
    expect(request?.body).toEqual({
      kind: "bambu_rfid",
      value: TAG,
      printer: "printer-1",
      unit_id: 0,
      slot: 3,
    });
  });

  test("Cancel closes Link an RFID tag without linking", async () => {
    const { api, user } = await openSpool(nfcOnly);
    await user.click(within(card()).getByRole("button", { name: "Link from slot…" }));
    const dialog = screen.getByRole("dialog", { name: "Link an RFID tag" });
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog", { name: "Link an RFID tag" })).toBeNull();
    expect(api.sent("POST", `${PATH}/rfid-tag`)).toEqual([]);
  });

  test("a slot listed without a review cannot link an RFID tag", async () => {
    const { api, user } = await openSpool(nfcOnly, {
      "GET /api/filament/rfid-tags/unlinked": {
        body: { slots: slots.map((slot) => ({ ...slot, placement_review: null })) },
      },
    });
    await user.click(within(card()).getByRole("button", { name: "Link from slot…" }));
    const dialog = within(screen.getByRole("dialog", { name: "Link an RFID tag" }));
    await user.click(await dialog.findByRole("button", { name: "Link h3c A · Position 3" }));
    await dialog.findByRole("alert");
    expect(api.sent("POST", `${PATH}/rfid-tag`)).toEqual([]);
  });
});

const SLOT = new URLSearchParams({
  printer: "printer-1",
  slot: "3",
  unit_id: "0",
  unit: "AMS 1",
  tag_kind: "bambu_rfid",
  tag: TAG,
  brand: "Polymaker",
  product: "PolyTerra PLA",
  color: "#2B2B2B",
  remaining: "80",
});
const MATCHED: PrinterSlot = {
  spool: null,
  placed: { code: "G7QXA" },
  color: { filament_id: "polymaker-polyterra-pla", color_id: "polyterra-black" },
  place: { code: "place-h2d", name: "h3c A", position: 3 },
  placement_review: amsReview,
};
const untagged: UntaggedSpool[] = [
  {
    code: "G7QXA",
    color_id: "polyterra-black",
    name: "Charcoal Black PolyTerra PLA",
    place: "Shelf A",
    remaining_grams: 820,
  },
  { code: "H8VPM", color_id: "polyterra-white", name: "Cotton White PolyTerra PLA", place: null, remaining_grams: 300 },
  {
    code: "J9KDS",
    color_id: "polyterra-black",
    name: "Charcoal Black PolyTerra PLA",
    place: null,
    remaining_grams: 1000,
  },
];

function openSlot(spools: UntaggedSpool[], routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", `/filament/spools/new?${SLOT}`);
  const api = fakeApi({
    "GET /api/filament/printer-slot": { body: MATCHED },
    "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
    "GET /api/filament/spools/untagged": { body: { spools } },
    ...routes,
  });
  render(<FilamentApp />);
  return { api, user: userEvent.setup() };
}

const which = () => screen.findByRole("dialog", { name: "Which of your spools is this?" });
const listed = (dialog: HTMLElement) =>
  within(dialog)
    .getAllByRole("listitem")
    .map((row) => row.textContent);

describe("Add this spool, when you have spools without an RFID tag", () => {
  test("asks which of your spools of the slot's color it is, and shows all on request", async () => {
    const { user } = await openSlot(untagged);
    const dialog = await which();
    expect(within(dialog).getByText("Picking a different spool moves G7QXA to Holding.")).toBeTruthy();
    expect(
      within(dialog).getByText(
        "h3c A · Position 3 reads an unlinked RFID tag. Picking a spool links the tag and places it here.",
      ),
    ).toBeTruthy();
    expect(listed(dialog)).toEqual([
      "Charcoal Black PolyTerra PLA · G7QXAShelf A · about 820 g leftThis one",
      "Charcoal Black PolyTerra PLA · J9KDSHolding · about 1000 g leftThis one",
      "Show all untagged spoolsWhen the slot's color was matched wrongly",
    ]);

    await user.click(within(dialog).getByRole("button", { name: /^Show all untagged spools/ }));

    expect(listed(dialog).map((row) => row?.match(/ · ([A-Z2-9]{5})/)?.[1])).toEqual(["G7QXA", "J9KDS", "H8VPM"]);
  });

  test("This one links the slot's tag to that spool and opens it", async () => {
    const linked: Spool = { ...nfcOnly, code: "G7QXA" };
    const { api, user } = await openSlot(untagged, {
      "POST /api/filament/spools/G7QXA/rfid-tag": { body: linked },
      "GET /api/filament/spools/G7QXA": { body: linked },
    });
    const dialog = await which();
    await user.click(within(dialog).getByRole("button", { name: "This one, spool G7QXA" }));

    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    expect(window.location.search).toBe("?from=printers");
    const [link] = api.sent("POST", "/api/filament/spools/G7QXA/rfid-tag");
    expect(link?.headers.get("X-Filament-Placement-Review")).toBe(amsReview);
    expect(link?.body).toEqual({
      kind: "bambu_rfid",
      value: TAG,
      printer: "printer-1",
      unit_id: 0,
      slot: 3,
    });
    expect(api.sent("POST", "/api/filament/spools")).toEqual([]);
  });

  test("a refused link stays in the dialog with the service's words", async () => {
    const { user } = await openSlot(untagged, {
      "POST /api/filament/spools/G7QXA/rfid-tag": {
        status: 409,
        body: { error: "That RFID tag is already on another spool." },
      },
    });
    const dialog = await which();
    await user.click(within(dialog).getByRole("button", { name: "This one, spool G7QXA" }));
    expect(await within(dialog).findByText("That RFID tag is already on another spool.")).toBeTruthy();
  });

  test("Add as a new spool goes on to the form", async () => {
    const { api, user } = await openSlot(untagged);
    await user.click(within(await which()).getByRole("button", { name: "Add as a new spool" }));
    expect(screen.getByText("Saving moves spool G7QXA to Holding.")).toBeTruthy();
    expect(screen.queryByRole("dialog", { name: "Which of your spools is this?" })).toBeNull();
    expect((screen.getByRole("textbox", { name: "RFID tag" }) as HTMLInputElement).value).toBe(TAG);
    expect(api.navigations()).toEqual([]);
  });

  test("Cancel goes back to Printers", async () => {
    const { api, user } = await openSlot(untagged);
    await user.click(within(await which()).getByRole("button", { name: "Cancel" }));
    expect(api.navigations()).toEqual(["/"]);
  });

  test("with none of the slot's color, it goes straight to the form", async () => {
    await openSlot(untagged.filter((spool) => spool.color_id !== "polyterra-black"));
    expect(await screen.findByRole("button", { name: "Save" })).toBeTruthy();
    expect(screen.queryByText(/its own code|links it to the slot/)).toBeNull();
    expect(screen.queryByRole("dialog", { name: "Which of your spools is this?" })).toBeNull();
  });
});

describe("Add a spool's RFID tag", () => {
  test("reads None until a tag an AMS reads is used, which is sent with its slot", async () => {
    window.history.replaceState(
      null,
      "",
      "/filament/spools/new?filament=polymaker-polyterra-pla&color=polyterra-black",
    );
    const api = fakeApi({
      "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
      "GET /api/filament/catalog/colors/polyterra-black": { body: charcoalPage },
      "GET /api/filament/rfid-tags/unlinked": { body: { slots } },
      "POST /api/filament/spools": { status: 201, body: { spools: [{ id: "spool-12", code: "K7Q2M" }] } },
      "GET /api/filament/spools/K7Q2M": { body: spool12 },
    });
    render(<FilamentApp />);
    const user = userEvent.setup();
    const field = () => screen.getByRole("textbox", { name: "RFID tag" }) as HTMLInputElement;
    const count = () => screen.getByRole("textbox", { name: "How many" }) as HTMLInputElement;
    await user.clear(await screen.findByRole("textbox", { name: "How many" }));
    await user.type(count(), "3");
    expect(count().value).toBe("3");
    expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "Holding");
    await user.click(await screen.findByRole("button", { name: "Use a tag from an AMS…" }));
    expect(field().value).toBe("None");

    const dialog = screen.getByRole("dialog", { name: "Link an RFID tag" });
    await user.click(await within(dialog).findByRole("button", { name: "Link h3c External right" }));

    expect(screen.queryByRole("dialog", { name: "Link an RFID tag" })).toBeNull();
    expect(field().value).toBe("0718293A4B5C6D7E");
    expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "h3c External right");
    // A tag is for one spool, so How many reads 1 and stays 1.
    expect(count().value).toBe("1");
    await user.type(count(), "2");
    expect(count().value).toBe("1");
    expect(screen.getByRole("heading", { level: 1, name: "Add a spool" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Aqua Blue" })).toBeTruthy();
    const [added] = api.sent("POST", "/api/filament/spools");
    expect(added?.headers.get("X-Filament-Placement-Review")).toBe(holderReview);
    expect(added?.body).toMatchObject({
      color_id: "polyterra-black",
      count: 1,
      rfid_tag: { kind: "bambu_rfid", value: "0718293A4B5C6D7E", printer: "printer-1", holder: "external:255" },
    });
  });
});
