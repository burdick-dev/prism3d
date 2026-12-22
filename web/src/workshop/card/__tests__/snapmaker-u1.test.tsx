import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { nth } from "../../../__tests__/items";
import { genericModel, printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import type { Toolhead } from "../../data/printers";
import { PrinterCard } from "../printer-card";

function head(label: string, diameter: number | null, temperature: number | null): Toolhead {
  return {
    label,
    temperature,
    target: 0,
    active: false,
    nozzle: {
      diameter,
      material: null,
      flow: null,
      wear: null,
      max_temp: null,
      serial: null,
      filament: null,
      filament_color: null,
      filament_id: null,
    },
  };
}

const local = "Moonraker · on your network";
const u1 = printer({
  details: { ...noDetails, firmware_version: "2.0.0", configured_mode: "cloud" },
  toolheads: [head("T3", 0.6, null), head("T1", 0.25, 0), head("T4", null, 30)],
});

test("a U1 lists sizes by tool label independently of temperatures; Cloud mode is only a setting", async () => {
  const user = userEvent.setup();
  render(<PrinterCard printer={u1} />);
  const pill = screen.getByRole("button", { name: local });
  expect(screen.getByText("Firmware 2.0.0")).toBeTruthy();
  expect(screen.queryByText(/cloud|synced/i)).toBeNull();
  const sizes = within(screen.getByRole("list", { name: "Nozzle diameters" }));
  const tiles = sizes.getAllByRole("listitem");
  expect(tiles).toHaveLength(4);
  expect(within(nth(tiles, 0)).getByText("0.25 mm")).toBeTruthy();
  expect(within(nth(tiles, 1)).getByText("not reported")).toBeTruthy();
  expect(within(nth(tiles, 2)).getByText("0.6 mm")).toBeTruthy();
  expect(within(nth(tiles, 3)).getByText("not reported")).toBeTruthy();
  await user.click(pill);
  const panel = within(screen.getByRole("dialog", { name: "Connection" }));
  expect(panel.getByText("Cloud mode")).toBeTruthy();
  expect(panel.getByText(/does not show whether the printer is connected/)).toBeTruthy();
  expect(panel.getByText("T1 0.25 mm · T3 0.6 mm")).toBeTruthy();
  expect(panel.queryByText(/synced|printer\.local/)).toBeNull();
  await user.keyboard("{Escape}");
  expect(document.activeElement).toBe(pill);
});

test("missing U1 metadata is omitted, and going offline closes the connection panel", async () => {
  const user = userEvent.setup();
  const view = render(<PrinterCard printer={printer()} />);
  expect(screen.queryByRole("heading", { name: "Nozzles" })).toBeNull();
  await user.click(screen.getByRole("button", { name: local }));
  expect(screen.queryByText(/Firmware|Mode set on the printer|Nozzles/)).toBeNull();
  view.rerender(<PrinterCard printer={printer({ details: { ...noDetails, configured_mode: "lan" } })} />);
  expect(screen.getByText("LAN mode")).toBeTruthy();
  view.rerender(<PrinterCard printer={{ ...u1, status: "unavailable" }} />);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(local)).toBeNull();
  expect(screen.queryByRole("heading", { name: "Nozzles" })).toBeNull();
  view.rerender(<PrinterCard printer={{ ...u1, model: genericModel }} />);
  expect(screen.queryByText(local)).toBeNull();
  expect(screen.queryByText(/Firmware/)).toBeNull();
  expect(screen.queryByRole("heading", { name: "Nozzles" })).toBeNull();
});
