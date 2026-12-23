import { describe, expect, test } from "bun:test";
import { tagOfParams, tagOfSlot } from "../rfid-tags";

const tag = { tag_kind: "bambu_rfid", tag: "A1B2", printer: "printer-1" };

describe("the slot a tag is read in", () => {
  test("Add this spool's tag names its AMS position, or its external holder", () => {
    expect(tagOfParams(new URLSearchParams({ ...tag, unit_id: "0", slot: "3" }))).toEqual({
      kind: "bambu_rfid",
      value: "A1B2",
      printer: "printer-1",
      unit_id: 0,
      slot: 3,
    });
    expect(
      tagOfParams(new URLSearchParams({ ...tag, external: "1", slot: "1", holder: "external:255", unit_id: "0" })),
    ).toEqual({ kind: "bambu_rfid", value: "A1B2", printer: "printer-1", holder: "external:255" });
    expect(tagOfParams(new URLSearchParams({ ...tag, external: "1" }))).toEqual({
      kind: "bambu_rfid",
      value: "A1B2",
      printer: "printer-1",
    });
  });

  test("a slot without a tag or a printer has no tag to link", () => {
    expect(tagOfParams(new URLSearchParams({ printer: "printer-1", slot: "3" }))).toBeNull();
    expect(tagOfParams(new URLSearchParams({ tag_kind: "bambu_rfid", tag: "A1B2" }))).toBeNull();
  });

  test("a listed slot without a holder or unit sends only its printer", () => {
    const slot = {
      printer: "printer-1",
      unit_id: null,
      slot: null,
      holder: null,
      kind: "bambu_rfid",
      value: "A1B2",
      place: "H2D External",
      position: null,
      filament: null,
      brand: null,
    };
    expect(tagOfSlot(slot)).toEqual({ kind: "bambu_rfid", value: "A1B2", printer: "printer-1" });
  });
});
