import { afterEach, expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { printerFixture } from "../../../fleet-data/__tests__/printer-fixture";
import { noDetails } from "../../../fleet-data/details";
import { cleanCardFixtures, mount } from "./parity-fixture";

afterEach(cleanCardFixtures);

const U1 = printerFixture({
  model: { id: "snapmaker-u1", name: "Snapmaker U1", description: "", protocol: "moonraker", drawing: "toolchanger" },
  details: { ...noDetails, firmware_version: "2.0.0", configured_mode: "cloud" },
});
const NETWORK = "Moonraker · on your network";

test("the U1 connection disclosure reports printer-set mode without operating the printer", async () => {
  const view = mount(U1);
  const trigger = await view.click(NETWORK);
  const panel = within(await view.screen.findByRole("dialog", { name: "Connection" }));
  expect(panel.getAllByRole("term").map((item) => item.textContent)).toEqual([
    "Moonraker on your network",
    "Firmware",
    "Mode set on the printer",
  ]);
  expect(panel.getAllByRole("definition").map((item) => item.textContent)).toEqual([
    "Connected",
    "2.0.0",
    "Cloud mode",
  ]);
  fireEvent.click(panel.getByRole("button", { name: "Close" }));
  await view.card.updateComplete;
  expect(view.screen.getByRole("button", { name: NETWORK, expanded: false })).toBe(trigger);
  expect(view.requests.filter(({ method }) => method !== "GET")).toEqual([]);
});

test("Compact removes an open U1 connection disclosure and reopening starts closed", async () => {
  const view = mount(U1, { layout: "compact" });
  await view.click(NETWORK);
  await view.screen.findByRole("dialog", { name: "Connection" });
  view.card.expanded = false;
  await view.card.updateComplete;
  expect(view.screen.queryByRole("button", { name: NETWORK })).toBeNull();
  expect(view.screen.queryByRole("dialog", { name: "Connection" })).toBeNull();
  view.card.expanded = true;
  await view.screen.findByRole("button", { name: NETWORK, expanded: false });
});

test("the connection trigger can toggle the desktop dialog closed", async () => {
  const view = mount(U1);
  await view.click(NETWORK);
  await view.screen.findByRole("dialog", { name: "Connection" });
  await view.click(NETWORK);
  expect(view.screen.queryByRole("dialog", { name: "Connection" })).toBeNull();
});
