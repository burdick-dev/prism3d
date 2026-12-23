import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import type { UnlinkedSlot } from "../../../data/rfid-tags";
import type { SpoolTag } from "../../../data/spools";
import { archived, at, click, detail, dialog, enter, path, screen, spool, submit, waitFor, within } from "./fixture";

afterEach(() => {
  document.body.replaceChildren();
});

const nfc: SpoolTag = { id: "tag-1", kind: "nfc", value: "04:A2:5B:7C:91:3E:80", added_at: at, released_at: null };
const rfid: SpoolTag = { id: "tag-2", kind: "bambu_rfid", value: "6A1F00112233C2D0", added_at: at, released_at: null };
const review = "86749745-2e6c-4a7d-b6cc-7d2e981af16b";
const slot: UnlinkedSlot = {
  printer: "printer-1",
  unit_id: 0,
  slot: 3,
  holder: null,
  kind: rfid.kind,
  value: rfid.value,
  place: "Workshop A",
  position: 3,
  filament: "Aqua PLA",
  brand: "Example",
  placement_review: review,
};
const slotsRoute = "GET /api/filament/rfid-tags/unlinked";
const linkRoute = `POST ${path}/rfid-tag`;

test("the tag card lists QR and owned tags, and archived tags cannot be added", async () => {
  await detail({
    ...archived,
    tags: [
      { ...nfc, released_at: at },
      { ...rfid, released_at: at },
    ],
  });
  const tags = within(await screen.findByRole("region", { name: "Tags" }));
  expect(tags.getAllByRole("listitem")).toHaveLength(3);
  expect(tags.queryByRole("button", { name: /Add|Remove|Link from slot/ })).toBeNull();
});

test("the NFC editor stays open on refusal and saves the typed tag on retry", async () => {
  const { api } = await detail(spool, { [`POST ${path}/tags`]: { status: 409, body: { error: "Tag is in use" } } });
  await click("Add a tag");
  const form = await dialog("Add a tag");
  enter("NFC tag ID", nfc.value, form);
  submit("Add tag", form);
  await form.findByRole("alert");
  api.route(`POST ${path}/tags`, ({ body }) => {
    expect(body).toEqual({ value: nfc.value });
    const updated = { ...spool, tags: [nfc] };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  submit("Add tag", form);
  await screen.findByRole("button", { name: `Remove NFC tag ${nfc.value}` });
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
});

test.each([nfc, rfid])("removing $kind releases the tag from the spool", async (tag) => {
  const { api } = await detail(
    { ...spool, tags: [tag] },
    {
      [`DELETE ${path}/tags/${tag.id}`]: () => {
        api.route(`GET ${path}`, { body: spool });
        return { body: spool };
      },
    },
  );
  await click(/Remove .* tag/);
  await waitFor(() => expect(screen.queryByRole("button", { name: /Remove .* tag/ }) === null).toBe(true));
  await screen.findByRole("button", { name: "Link from slot…" });
});

test("linking a slot sends the printer report and makes RFID removable", async () => {
  const { api } = await detail(spool, { [slotsRoute]: { body: { slots: [slot] } } });
  api.route(linkRoute, ({ body, headers }) => {
    expect(body).toEqual({ kind: rfid.kind, value: rfid.value, printer: "printer-1", unit_id: 0, slot: 3 });
    expect(headers.get("X-Filament-Placement-Review")).toBe(review);
    const updated = { ...spool, tags: [rfid] };
    api.route(`GET ${path}`, { body: updated });
    return { body: updated };
  });
  await click("Link from slot…");
  await click("Link Workshop A · Position 3", await dialog("Link an RFID tag"));
  await screen.findByRole("button", { name: `Remove RFID tag ${rfid.value}` });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the RFID dialog waits for slots before offering an empty list", async () => {
  const slots = Promise.withResolvers<{ body: { slots: UnlinkedSlot[] } }>();
  await detail(spool, { [slotsRoute]: () => slots.promise });
  await click("Link from slot…");
  const picker = await dialog("Link an RFID tag");
  await picker.findByRole("status", { name: "Loading" });
  expect(picker.queryByRole("button", { name: /^Link/ })).toBeNull();
  slots.resolve({ body: { slots: [] } });
  await waitFor(() => expect(picker.queryByRole("status") === null).toBe(true));
  await click("Cancel", picker);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
});

test("an unavailable RFID slot list cannot link and Escape returns focus to its trigger", async () => {
  await detail(spool, { [slotsRoute]: { status: 503 } });
  const opener = await screen.findByRole("button", { name: "Link from slot…" });
  opener.focus();
  fireEvent.click(opener);
  const shown = await screen.findByRole("dialog", { name: "Link an RFID tag" });
  const picker = within(shown);
  expect((await picker.findByRole("alert")).getAttribute("role")).toBe("alert");
  expect(picker.queryByRole("button", { name: /^Link Workshop/ })).toBeNull();
  const canceled = new Event("cancel", { cancelable: true });
  fireEvent(shown, canceled);
  expect(canceled.defaultPrevented).toBe(true);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
  expect(document.activeElement === opener).toBe(true);
});

test("linking blocks dismissal until a refused request finishes", async () => {
  const pending = Promise.withResolvers<{ status: number; body: { error: string } }>();
  const { api } = await detail(spool, {
    [slotsRoute]: { body: { slots: [slot] } },
    [linkRoute]: () => pending.promise,
  });
  await click("Link from slot…");
  const picker = await dialog("Link an RFID tag");
  await click("Link Workshop A · Position 3", picker);
  await waitFor(() => expect(picker.getByRole("button", { name: "Cancel" })).toHaveProperty("disabled", true));
  const stale = { code: "stale_placement_review", error: "Slot changed" };
  pending.resolve({ status: 409, body: stale });
  expect((await picker.findByRole("alert")).getAttribute("data-error")).toBe(stale.code);
  expect(picker.getByRole("button", { name: "Link Workshop A · Position 3" })).toHaveProperty("disabled", true);
  expect(api.sent("POST", `${path}/rfid-tag`).map(({ headers }) => headers.get("X-Filament-Placement-Review"))).toEqual(
    [review],
  );
  await click("Cancel", picker);
  await waitFor(() => expect(screen.queryByRole("dialog") === null).toBe(true));
});

test("an RFID slot without a proof cannot send a link", async () => {
  const { api } = await detail(spool, { [slotsRoute]: { body: { slots: [{ ...slot, placement_review: null }] } } });
  await click("Link from slot…");
  const picker = await dialog("Link an RFID tag");
  await click("Link Workshop A · Position 3", picker);
  expect((await picker.findByRole("alert")).getAttribute("data-error")).toBe("stale_placement_review");
  expect(api.sent("POST", `${path}/rfid-tag`)).toEqual([]);
});
