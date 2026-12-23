import { expect, test } from "bun:test";
import type { Connection } from "../resources";
import { tailnetLine } from "../token-view";

const time = "2026-12-01T12:00:00Z";
const model: Connection = {
  kind: "access_token",
  saved_at: time,
  tailnet: "tailnet.example",
  read_at: time,
  read_failure: null,
  devices: 1,
};

test.each([
  ["2026-12-01T12:00:10Z", "just now"],
  ["2026-12-01T12:01:10Z", "a minute ago"],
  ["2026-12-01T12:04:10Z", "4 minutes ago"],
])("formats the saved tailnet summary at %s", (clock, relative) => {
  expect(tailnetLine(model, Date.parse(clock))).toBe(`tailnet.example · 1 device · read ${relative}`);
});

test("a tailnet read at least an hour ago shows its date and time", () => {
  const local = new Date(time).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
  expect(tailnetLine(model, Date.parse("2026-12-01T13:00:00Z"))).toBe(`tailnet.example · 1 device · read ${local}`);
});
