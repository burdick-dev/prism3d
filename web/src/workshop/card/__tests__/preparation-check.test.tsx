import { expect, test } from "bun:test";
import { render, screen, within } from "../../../__tests__/as-admin";
import { type Access, AccessContext } from "../../../access";
import { printer, x1cModel } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { PrinterCard } from "../printer-card";

const details = { ...noDetails, preparing: "Auto bed levelling", layer: 0 };
const preparing = printer({
  model: x1cModel,
  job_state: "printing",
  job_name: "bracket.gcode",
  details,
});
const statusName = { name: "Automatic plate check" };

test.each([
  ["checking", "Checking plate…"],
  ["change", "Possible obstruction"],
  ["match", "No obvious change"],
  ["lighting", "Unable to compare"],
  ["proportions", "Unable to compare"],
  ["alignment", "Unable to compare"],
  ["unavailable", "Unable to compare"],
] as const)("a collapsed printer card announces %s during preparation", (preparation_result, label) => {
  render(
    <PrinterCard printer={{ ...preparing, preparation_result }} disclosure={{ expanded: false, onToggle() {} }} />,
  );
  const status = within(screen.getByRole("status", statusName));
  expect(status.getByRole("paragraph").getAttribute("data-result")).toBe(preparation_result);
  status.getByText(label);
  status.getByText(/Keep clear while the printer is running.*Inspect in person when safe/);
  expect(status.queryByRole("button")).toBeNull();
  expect(status.queryByRole("img")).toBeNull();
  screen.getByText("bracket.gcode");
});

test("the live status updates in place, then disappears at layer one even if telemetry keeps the last result", () => {
  const { rerender } = render(<PrinterCard printer={preparing} />);
  const status = screen.getByRole("status", statusName);
  expect(status.textContent).toBe("");
  const checked = { ...preparing, preparation_result: "match" } as const;
  rerender(<PrinterCard printer={checked} />);
  expect(screen.getByRole("status", statusName)).toBe(status);
  within(status).getByText("No obvious change");
  rerender(<PrinterCard printer={{ ...checked, details: { ...details, layer: 1 } }} />);
  expect(screen.queryByRole("status", statusName)).toBeNull();
});

test.each([
  { job_state: "paused" },
  { status: "unavailable" },
  { details: { ...noDetails, layer: 0 } },
  { details: { ...noDetails, preparing: "Homing", layer: null } },
  { details: undefined },
])("does not show a stale result outside reported first-layer preparation: %j", (later) => {
  render(<PrinterCard printer={{ ...preparing, preparation_result: "change", ...later }} />);
  expect(screen.queryByText("Possible obstruction")).toBeNull();
});

test.each<Access>([{ role: "guest" }, { role: "member", profile: "bob", version: 0, printer_ids: null }])(
  "hides advisory data in the card for $role even when present",
  (access) => {
    render(
      <AccessContext value={access}>
        <PrinterCard printer={{ ...preparing, preparation_result: "change" }} />
      </AccessContext>,
    );
    expect(screen.queryByText("Possible obstruction")).toBeNull();
    screen.getByText("bracket.gcode");
  },
);
