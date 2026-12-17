import { expect, test } from "bun:test";
import { render } from "@testing-library/react";
import type { Spool, SpoolPlace } from "../data/spools";
import { Status } from "../spool-page/spool-header";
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
  expect(badge({ ...spool12, place: null })).toBe("Not placed");
  expect(badge({ ...spool12, place: at("shelf") })).toBeNull();
});
