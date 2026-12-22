import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import type { Spool, SpoolPlace } from "../data/spools";
import { HeaderAction, Status } from "../spool-page/spool-header";
import { spool12 } from "./spool-fixtures";

const at = (kind: SpoolPlace["kind"]): SpoolPlace => ({
  code: "p",
  name: "Place",
  kind,
  path: "Place",
  column: null,
  row: null,
  position: null,
});

const badge = (spool: Spool) => {
  const { container, unmount } = render(<Status spool={spool} />);
  const shown = container.querySelector(".status-pill")?.textContent ?? null;
  unmount();
  return shown;
};

test("a spool's badge says it is finished with, or where it is when that is worth saying", () => {
  const usedUp = { ...spool12, archived_at: "2026-12-10T12:00:00Z" };
  expect(badge({ ...usedUp, removed_at: "2026-12-17T09:00:00Z" })).toBe("Removed");
  expect(badge(usedUp)).toBe("Used up");
  expect(badge({ ...usedUp, archive_reason: "damaged" })).toBe("Archived");
  expect(badge({ ...spool12, place: at("ams") })).toBe("In a printer");
  expect(badge({ ...spool12, place: at("external") })).toBe("In a printer");
  expect(badge({ ...spool12, place: at("dryer") })).toBe("Drying");
  expect(badge({ ...spool12, place: null })).toBe("Holding");
  expect(badge({ ...spool12, place: at("shelf") })).toBeNull();
});

const actions = (spool: Spool) => {
  const { unmount } = render(
    <HeaderAction spool={spool} moving={false} onPutOn={() => {}} onMove={() => {}} onOpen={() => {}} />,
  );
  const named = screen.queryAllByRole("button").map((button) => button.textContent);
  unmount();
  return named;
};

test("a spool in stock can be weighed or moved, a used-up one only edited, a removed one nothing", () => {
  expect(actions(spool12)).toEqual(["More ▾", "Print label", "Move", "Update weight"]);
  const loose = { ...spool12, bought_as: "refill" as const, holder: null };
  expect(actions(loose)).toEqual(["More ▾", "Print label", "Move", "Put on a reusable spool"]);
  const usedUp = { ...spool12, archived_at: "2026-12-10T12:00:00Z" };
  expect(actions(usedUp)).toEqual(["More ▾"]);
  expect(actions({ ...usedUp, removed_at: "2026-12-17T09:00:00Z" })).toEqual([]);
});
