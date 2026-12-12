import { expect, jest, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

const path = "/api/home-assistant/power/readings";
const route = `GET ${path}`;

function cardNamed(name: string) {
  const card = screen.getAllByRole("article").find((each) => within(each).queryByRole("heading", { name }));
  if (!card) throw new Error(`No printer card for ${name}`);
  return within(card);
}

test("shows live power independently of printer reachability and keeps a measured zero", async () => {
  const api = workshop([
    printer({ id: "1", name: "Bench", status: "unavailable" }),
    printer({ id: "2", name: "U1" }),
    printer({ id: "3", name: "Unbound" }),
  ]);
  api.route(route, {
    body: {
      readings: [
        { printer_id: "2", power: { state: "0", unit: "W" }, plug_state: { state: "off", unit: null } },
        { printer_id: "1", power: { state: "9", unit: "W" }, plug_state: { state: "on", unit: null } },
      ],
    },
  });
  render(<WorkshopScreen />);
  await screen.findByText("9 W");

  const bench = cardNamed("Bench");
  expect(bench.getByText("Offline")).toBeTruthy();
  const offlineReadings = within(bench.getByRole("region", { name: "Power readings" }));
  expect(offlineReadings.getByText("Power now")).toBeTruthy();
  expect(offlineReadings.getByText("9 W")).toBeTruthy();
  expect(offlineReadings.getByText("Plug")).toBeTruthy();
  expect(offlineReadings.getByText("On")).toBeTruthy();
  const onlineReadings = within(cardNamed("U1").getByRole("region", { name: "Power readings" }));
  expect(onlineReadings.getByText("0 W")).toBeTruthy();
  expect(onlineReadings.getByText("Off")).toBeTruthy();
  expect(cardNamed("Unbound").queryByRole("region", { name: "Power readings" })).toBeNull();
});

test("distinguishes an unavailable role from an unconfigured one", async () => {
  const api = workshop([
    printer({ id: "1", name: "Meter" }),
    printer({ id: "2", name: "Plug only" }),
    printer({ id: "3", name: "Energy only" }),
  ]);
  api.route(route, {
    body: {
      readings: [
        { printer_id: "1", power: { state: "unavailable", unit: null }, plug_state: null },
        { printer_id: "2", plug_state: { state: "unavailable", unit: null } },
        { printer_id: "3", energy: { state: "42", unit: "kWh" } },
      ],
    },
  });
  render(<WorkshopScreen />);
  await screen.findByText("Power now");

  const meter = within(cardNamed("Meter").getByRole("region", { name: "Power readings" }));
  expect(meter.getByText("Unavailable")).toBeTruthy();
  expect(meter.queryByText("Plug")).toBeNull();
  const plug = within(cardNamed("Plug only").getByRole("region", { name: "Power readings" }));
  expect(plug.getByText("Plug")).toBeTruthy();
  expect(plug.getByText("Unavailable")).toBeTruthy();
  expect(plug.queryByText("Power now")).toBeNull();
  expect(cardNamed("Energy only").queryByRole("region", { name: "Power readings" })).toBeNull();
});

test("refreshes one fleet snapshot separately from printer ticks", async () => {
  jest.useFakeTimers();
  try {
    const api = workshop([printer({ id: "1", name: "U1" }), printer({ id: "2", name: "Bench" })]);
    api.route(route, {
      body: {
        readings: [
          { printer_id: "1", power: { state: "9", unit: "W" } },
          { printer_id: "2", power: { state: "186", unit: "W" } },
        ],
      },
    });
    const { unmount } = render(<WorkshopScreen />);
    await act(async () => {});
    expect(screen.getByText("9 W")).toBeTruthy();
    api.route(route, { body: { readings: [{ printer_id: "1", power: { state: "0.2", unit: "kW" } }] } });
    api.route("GET /api/printers", {
      body: [printer({ id: "1", name: "U1" }), printer({ id: "2", name: "Bench", status: "unavailable" })],
    });

    await act(async () => jest.advanceTimersByTime(2000));
    expect(cardNamed("Bench").getByText("Offline")).toBeTruthy();
    expect(screen.getByText("186 W")).toBeTruthy();
    expect(api.sent("GET", path)).toHaveLength(1);

    await act(async () => jest.advanceTimersByTime(8000));
    expect(screen.getByText("0.2 kW")).toBeTruthy();
    expect(cardNamed("Bench").queryByRole("region", { name: "Power readings" })).toBeNull();
    expect(api.sent("GET", path)).toHaveLength(2);

    unmount();
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(api.sent("GET", path)).toHaveLength(2);
  } finally {
    jest.useRealTimers();
  }
});

test("an unavailable readings endpoint does not block the card or leave stale live values", async () => {
  jest.useFakeTimers();
  try {
    const api = workshop();
    api.route(route, { status: 503 });
    render(<WorkshopScreen />);
    await act(async () => {});
    expect(cardNamed("U1").queryByRole("region", { name: "Power readings" })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();

    api.route(route, { body: { readings: [{ printer_id: "1", power: { state: "9", unit: "W" } }] } });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(cardNamed("U1").getByText("9 W")).toBeTruthy();

    api.route(route, { status: 503 });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(cardNamed("U1").queryByRole("region", { name: "Power readings" })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  } finally {
    jest.useRealTimers();
  }
});
