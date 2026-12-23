import { afterEach, expect, test } from "bun:test";
import type { Session } from "@prism3d/shared/runtime";
import { within } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import type { Printer } from "../../../fleet-data/printers";
import { cleanup, mount, printer, x1c } from "./fixture";

afterEach(cleanup);

const details = { ...noDetails, preparing: "Auto bed levelling", layer: 0 };
const preparing = printer({ model: x1c, job_state: "printing", job_name: "bracket.gcode", details });
const statusName = { name: "Automatic plate check" };

test.each([
  ["checking", false],
  ["change", true],
  ["match", false],
  ["lighting", true],
  ["proportions", true],
  ["alignment", true],
  ["unavailable", true],
] as const)("the automatic %s advisory has no printer or image actions", async (preparation_result, warning) => {
  const { screen, summary, requests } = await mount({ ...preparing, preparation_result });
  const status = within(screen.getByRole("status", statusName));
  expect(status.getByRole("paragraph").getAttribute("data-result")).toBe(preparation_result);
  expect(status.getByRole("paragraph").getAttribute("data-warning")).toBe(String(warning));
  expect(status.queryByRole("button")).toBeNull();
  expect(status.queryByRole("img")).toBeNull();
  expect(summary.getByText("bracket.gcode").getAttribute("title")).toBe("bracket.gcode");
  expect(requests).toEqual([]);
});

test("the advisory updates its live region in place, then disappears at layer one", async () => {
  const { screen, update } = await mount(preparing);
  const status = screen.getByRole("status", statusName);
  expect(within(status).queryByRole("paragraph")).toBeNull();
  const checked: Printer = { ...preparing, preparation_result: "match" };
  await update(checked);
  expect(screen.getByRole("status", statusName)).toBe(status);
  expect(within(status).getByRole("paragraph").getAttribute("data-result")).toBe("match");
  await update({ ...checked, details: { ...details, layer: 1 } });
  expect(screen.queryByRole("status", statusName)).toBeNull();
});

test.each<Partial<Printer>>([
  { job_state: "paused" },
  { status: "unavailable" },
  { details: { ...noDetails, layer: 0 } },
  { details: { ...noDetails, preparing: "Homing", layer: null } },
  { details: undefined },
])("does not render a stale advisory outside reported first-layer preparation: %j", async (later) => {
  const { screen } = await mount({ ...preparing, preparation_result: "change", ...later });
  expect(screen.queryByRole("status", statusName)).toBeNull();
});

test.each<Session["access"]>([
  { role: "guest" },
  { role: "member", profile: "fixture", version: 0, printer_ids: null },
])("withholds an advisory from a $role even when present in the prop", async (access) => {
  const { screen, summary } = await mount(
    { ...preparing, preparation_result: "change" },
    { session: { epoch: 1, access } },
  );
  expect(screen.queryByRole("status", statusName)).toBeNull();
  expect(summary.getByText("bracket.gcode").getAttribute("title")).toBe("bracket.gcode");
});
