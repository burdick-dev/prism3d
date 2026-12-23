import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { PrinterSlot } from "../data/printer-slot";
import type { UnlinkedSlot, UntaggedSpool } from "../data/rfid-tags";
import type { Spool } from "../data/spools";
import { polyterra } from "./fixtures";
import { spool12 } from "./spool-fixtures";

// What the RFID dialogs and Add this spool do while an answer is still on its way.

type Reply = { status?: number; body?: unknown };

/** A reply the test sends when it chooses. */
function later() {
  let send: (reply: Reply) => void = () => {};
  const reply = new Promise<Reply>((resolve) => {
    send = resolve;
  });
  return { reply: () => reply, send: (answer: Reply) => send(answer) };
}

const TAG = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const review = "563f906d-fa85-44fa-b7af-957b95e3425d";
const nfcOnly: Spool = { ...spool12, tags: spool12.tags.filter((tag) => tag.kind === "nfc") };
const slot: UnlinkedSlot = {
  printer: "printer-1",
  unit_id: 0,
  slot: 3,
  holder: null,
  kind: "bambu_rfid",
  value: TAG,
  place: "h3c A",
  position: 3,
  filament: "Orange PLA Basic",
  brand: "Bambu Lab",
  placement_review: review,
};
const refused = { status: 409, body: { error: "The printer does not read that RFID tag in that slot now." } };

async function openSpool(routes: Parameters<typeof fakeApi>[0]) {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  fakeApi({ "GET /api/filament/spools/K7Q2M": { body: nfcOnly }, ...routes });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  const user = userEvent.setup();
  await user.click(
    within(screen.getByRole("region", { name: "Tags" })).getByRole("button", { name: "Link from slot…" }),
  );
  return { user, dialog: screen.getByRole("dialog", { name: "Link an RFID tag" }) };
}

describe("Link an RFID tag, while it waits", () => {
  test("says it is loading until the slots come, and Not listed? only for a finished empty list", async () => {
    const slots = later();
    const { dialog } = await openSpool({ "GET /api/filament/rfid-tags/unlinked": slots.reply });

    expect(within(dialog).getByText("Loading…")).toBeTruthy();
    expect(within(dialog).queryByText(/^Not listed\?/)).toBeNull();

    slots.send({ body: { slots: [] } });

    expect(await within(dialog).findByText(/^Not listed\?/)).toBeTruthy();
    expect(within(dialog).queryByText("Loading…")).toBeNull();
  });

  test("cannot be closed while a link is on its way, and can again after a refusal", async () => {
    const link = later();
    const { user, dialog } = await openSpool({
      "GET /api/filament/rfid-tags/unlinked": { body: { slots: [slot] } },
      "POST /api/filament/spools/K7Q2M/rfid-tag": link.reply,
    });

    await user.click(await within(dialog).findByRole("button", { name: "Link h3c A · Position 3" }));
    const cancel = within(dialog).getByRole("button", { name: "Cancel" }) as HTMLButtonElement;
    // Escape is the browser's; the Playwright scenario checks it.
    expect(cancel.disabled).toBe(true);

    link.send(refused);
    expect(await within(dialog).findByText("The printer does not read that RFID tag in that slot now.")).toBeTruthy();
    expect(cancel.disabled).toBe(false);
    await user.click(cancel);
    expect(screen.queryByRole("dialog", { name: "Link an RFID tag" })).toBeNull();
  });
});

const SLOT = new URLSearchParams({
  printer: "printer-1",
  slot: "3",
  unit_id: "0",
  tag_kind: "bambu_rfid",
  tag: TAG,
  brand: "Polymaker",
  product: "PolyTerra PLA",
  color: "#2B2B2B",
});
const MATCHED: PrinterSlot = {
  spool: null,
  color: { filament_id: "polymaker-polyterra-pla", color_id: "polyterra-black" },
  place: { code: "place-h2d", name: "h3c A", position: 3 },
  placement_review: review,
};
const seven: UntaggedSpool = {
  code: "G7QXA",
  color_id: "polyterra-black",
  name: "Charcoal Black PolyTerra PLA",
  place: null,
  remaining_grams: 820,
};

function openSlot(routes: Parameters<typeof fakeApi>[0]) {
  window.history.replaceState(null, "", `/filament/spools/new?${SLOT}`);
  fakeApi({
    "GET /api/filament/printer-slot": { body: MATCHED },
    "GET /api/filament/catalog/filaments/polymaker-polyterra-pla": { body: polyterra },
    ...routes,
  });
  render(<FilamentApp />);
  return userEvent.setup();
}

const save = async () => (await screen.findByRole("button", { name: "Save" })) as HTMLButtonElement;

describe("Add this spool, while your untagged spools are read", () => {
  test("Save waits for them, and with none of the slot's color the form is ready", async () => {
    const untagged = later();
    openSlot({ "GET /api/filament/spools/untagged": untagged.reply });

    const button = await save();
    expect(button.disabled).toBe(true);
    untagged.send({ body: { spools: [] } });

    await waitFor(() => expect(button.disabled).toBe(false));
    expect(screen.queryByRole("dialog", { name: "Which of your spools is this?" })).toBeNull();
  });

  test("when they cannot be read, it says so and Save stays unavailable", async () => {
    openSlot({ "GET /api/filament/spools/untagged": { status: 500 } });

    expect(
      await screen.findByText("Your spools without an RFID tag could not be read. Reload the page to try again."),
    ).toBeTruthy();
    expect((await save()).disabled).toBe(true);
  });

  test("Add as a new spool waits for a link on its way, and comes back after a refusal", async () => {
    const link = later();
    const user = openSlot({
      "GET /api/filament/spools/untagged": { body: { spools: [seven] } },
      "POST /api/filament/spools/G7QXA/rfid-tag": link.reply,
    });
    const dialog = await screen.findByRole("dialog", { name: "Which of your spools is this?" });
    expect((await save()).disabled).toBe(true);

    await user.click(within(dialog).getByRole("button", { name: "This one, spool G7QXA" }));
    const fresh = within(dialog).getByRole("button", { name: "Add as a new spool" }) as HTMLButtonElement;
    expect(fresh.disabled).toBe(true);

    link.send(refused);
    expect(await within(dialog).findByText("The printer does not read that RFID tag in that slot now.")).toBeTruthy();
    expect(fresh.disabled).toBe(false);
    await user.click(fresh);
    expect((await save()).disabled).toBe(false);
  });
});
