import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import type { Spool, SpoolTag } from "../data/spools";
import { spool12 } from "./spool-fixtures";

const PATH = "/api/filament/spools/12";

async function open(spool: Spool, routes: Parameters<typeof fakeApi>[0] = {}) {
  window.history.replaceState(null, "", "/filament/spools/12");
  const api = fakeApi({ [`GET ${PATH}`]: { body: spool }, ...routes });
  render(<FilamentApp />);
  await screen.findByRole("heading", { level: 1, name: "Aqua Blue" });
  return { api, user: userEvent.setup() };
}

const card = () => screen.getByRole("region", { name: "Tags" });

const rows = () =>
  within(card())
    .getAllByRole("listitem")
    .map((row) => row.textContent);

const nfc: SpoolTag = {
  id: "new",
  kind: "nfc",
  value: "04:C3:D4",
  added_at: "2026-12-11T10:00:00Z",
  released_at: null,
};

describe("Tags", () => {
  test("the card lists the QR label, then each tag with where it came from", async () => {
    await open(spool12);

    expect(rows()).toEqual([
      "QR labelOpens this spool#12",
      "Bambu RFIDTag 6A1F…C2D0From the AMS",
      "NFC tag04:A2:5B:7C:91:3E:80Remove",
    ]);
  });

  test("Add a tag links a typed NFC tag, and a refusal stays in the dialog with the service's words", async () => {
    const added = { ...spool12, tags: [...spool12.tags, nfc] };
    let refuse = true;
    const { api, user } = await open(spool12, {
      [`POST ${PATH}/tags`]: () =>
        refuse ? { status: 409, body: { error: "That NFC tag is already on another spool." } } : { body: added },
    });

    await user.click(within(card()).getByRole("button", { name: "Add a tag" }));
    const dialog = screen.getByRole("dialog", { name: "Add a tag" });
    await user.click(within(dialog).getByRole("button", { name: "Add tag" }));
    expect(within(dialog).getByText("Type the tag's ID.")).toBeTruthy();
    expect(api.sent("POST", `${PATH}/tags`)).toHaveLength(0);

    await user.type(within(dialog).getByRole("textbox", { name: "NFC tag ID" }), "04:C3:D4");
    await user.click(within(dialog).getByRole("button", { name: "Add tag" }));
    expect(await within(dialog).findByText("That NFC tag is already on another spool.")).toBeTruthy();

    refuse = false;
    await user.click(within(dialog).getByRole("button", { name: "Add tag" }));

    expect(api.sent("POST", `${PATH}/tags`).at(-1)?.body).toEqual({ value: "04:C3:D4" });
    expect(screen.queryByRole("dialog", { name: "Add a tag" })).toBeNull();
    expect(rows().at(-1)).toBe("NFC tag04:C3:D4Remove");
  });

  test("Remove takes an NFC tag off, and the history says so", async () => {
    const removed: Spool = {
      ...spool12,
      tags: spool12.tags.filter((tag) => tag.kind !== "nfc"),
      history: [
        ...spool12.history,
        { kind: "tag_removed", detail: { kind: "nfc", value: "04:A2:5B:7C:91:3E:80" }, at: "2026-12-11T10:00:00Z" },
      ],
    };
    const { api, user } = await open(spool12, { [`DELETE ${PATH}/tags/nfc`]: { body: removed } });

    await user.click(within(card()).getByRole("button", { name: "Remove NFC tag 04:A2:5B:7C:91:3E:80" }));

    expect(api.sent("DELETE", `${PATH}/tags/nfc`)).toHaveLength(1);
    expect(rows()).toHaveLength(2);
    const history = screen.getByRole("region", { name: "History" });
    expect(within(history).getByText("NFC tag removed")).toBeTruthy();
  });

  test("a used up spool's label still opens it, its released tag is free, and it takes no new tag", async () => {
    const usedUp: Spool = {
      ...spool12,
      archived_at: "2026-11-28T10:00:00Z",
      archive_reason: "used_up",
      tags: [{ ...spool12.tags[0], released_at: "2026-11-28T10:00:00Z" } as SpoolTag],
    };
    await open(usedUp);

    expect(rows()).toEqual([
      "QR labelStill opens this spool#12",
      "Bambu RFIDReleased on 28 Nov 2026, free for another spool—",
    ]);
    expect(within(card()).queryByRole("button", { name: "Add a tag" })).toBeNull();
  });
});
