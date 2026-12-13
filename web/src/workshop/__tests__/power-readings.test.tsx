import { expect, jest, test } from "bun:test";
import { act, render, renderHook, screen, within } from "@testing-library/react";
import { CardPower } from "../card/plug-control";
import { usePowerReadings } from "../data/use-power-readings";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

const path = "/api/home-assistant/power/readings";
const route = `GET ${path}`;
const deviceControls = { name: "Device controls" };

function cardNamed(name: string) {
  const card = screen.getAllByRole("article").find((each) => within(each).queryByRole("heading", { name }));
  if (!card) throw new Error(`No printer card for ${name}`);
  return within(card);
}

test("shows a measured zero for an on plug even when its printer is offline", async () => {
  const api = workshop([
    printer({ id: "1", name: "Bench", status: "unavailable" }),
    printer({ id: "2", name: "U1" }),
    printer({ id: "3", name: "Unbound" }),
  ]);
  api.route(route, {
    body: {
      readings: [
        { printer_id: "2", power: { state: "9", unit: "W" }, plug_state: { state: "off", unit: null } },
        { printer_id: "1", power: { state: "0", unit: "W" }, plug_state: { state: "on", unit: null } },
      ],
    },
  });
  render(<WorkshopScreen />);
  await screen.findByText("0 W");

  const bench = cardNamed("Bench");
  expect(bench.getByText("Offline")).toBeTruthy();
  const offlineReadings = within(bench.getByRole("group", deviceControls));
  expect(offlineReadings.getByText("0 W")).toBeTruthy();
  expect(offlineReadings.getByText("Power: on")).toBeTruthy();
  expect(offlineReadings.queryByRole("switch")).toBeNull();
  const onlineReadings = within(cardNamed("U1").getByRole("group", deviceControls));
  expect(onlineReadings.getByText("Power: off")).toBeTruthy();
  expect(onlineReadings.queryByText(/\d W|^[—–-]$/)).toBeNull();
  expect(cardNamed("Unbound").queryByRole("group", deviceControls)).toBeNull();
});

test("a plug with a binding revision is still read-only without command refresh", () => {
  render(
    <CardPower
      printer={printer()}
      reading={{
        printer_id: "1",
        revision: "adc27e71-032c-4aa0-8ec0-7718bb715625",
        plug_state: { state: "on", unit: null },
        power: { state: "0", unit: "W" },
      }}
      onNotice={() => {}}
    />,
  );
  expect(screen.getByText("Power: on")).toBeTruthy();
  expect(screen.getByText("0 W")).toBeTruthy();
  expect(screen.queryAllByRole("switch")).toHaveLength(0);
});

test.each([
  { state: "unavailable", unit: null },
  { state: "NaN", unit: "W" },
  { state: "", unit: "W" },
  { state: "12", unit: null },
])("omits invalid draw for an on plug: %j", async (power) => {
  const api = workshop();
  api.route(route, {
    body: { readings: [{ printer_id: "1", plug_state: { state: "on", unit: null }, power }] },
  });
  render(<WorkshopScreen />);
  const devices = within(await screen.findByRole("group", deviceControls));
  expect(devices.queryAllByText(/ W$|NaN|^W$|^12$|^[—–-]$|Power unavailable/).map((node) => node.textContent)).toEqual(
    [],
  );
});

test("labels a meter-only reading as power draw without offering a switch", async () => {
  const api = workshop();
  api.route(route, { body: { readings: [{ printer_id: "1", power: { state: "24", unit: "W" } }] } });
  render(<WorkshopScreen />);
  const devices = within(await screen.findByRole("group", deviceControls));
  expect(devices.getByText("Power draw")).toBeTruthy();
  expect(devices.getByText("24 W")).toBeTruthy();
  expect(devices.queryByRole("switch")).toBeNull();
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
  await screen.findByText("Power unavailable");

  const meter = within(cardNamed("Meter").getByRole("group", deviceControls));
  expect(meter.getByText("Power unavailable")).toBeTruthy();
  expect(meter.queryByText("Plug unavailable")).toBeNull();
  expect(meter.queryByRole("switch")).toBeNull();
  const plug = within(cardNamed("Plug only").getByRole("group", deviceControls));
  expect(plug.getByText("Plug unavailable")).toBeTruthy();
  expect(plug.queryByText("Power unavailable")).toBeNull();
  expect(cardNamed("Energy only").queryByRole("group", deviceControls)).toBeNull();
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
    expect(cardNamed("Bench").queryByRole("group", deviceControls)).toBeNull();
    expect(api.sent("GET", path)).toHaveLength(2);

    unmount();
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(api.sent("GET", path)).toHaveLength(2);
  } finally {
    jest.useRealTimers();
  }
});

test("the readings poll keeps configured roles unavailable until it recovers or confirms detachment", async () => {
  jest.useFakeTimers();
  try {
    const api = workshop();
    api.route(route, { status: 503 });
    render(<WorkshopScreen />);
    await act(async () => {});
    expect(cardNamed("U1").queryByRole("group", deviceControls)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();

    api.route(route, { body: { readings: [{ printer_id: "1", power: { state: "9", unit: "W" } }] } });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(cardNamed("U1").getByText("9 W")).toBeTruthy();

    api.route(route, { body: { readings: [{ printer_id: "1", power: { state: "unavailable", unit: null } }] } });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(cardNamed("U1").getByText("Power unavailable")).toBeTruthy();

    api.route(route, { status: 503 });
    await act(async () => jest.advanceTimersByTime(10_000));
    const unavailable = within(cardNamed("U1").getByRole("group", deviceControls));
    expect(unavailable.getByText("Power unavailable")).toBeTruthy();
    expect(unavailable.queryByText("Plug unavailable")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();

    api.route(route, { body: { readings: [{ printer_id: "1", power: { state: "12", unit: "W" } }] } });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(cardNamed("U1").getByText("12 W")).toBeTruthy();

    api.route(route, () => {
      throw new TypeError("network unavailable");
    });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(cardNamed("U1").getByText("Power unavailable")).toBeTruthy();
    expect(cardNamed("U1").queryByText("12 W")).toBeNull();

    api.route(route, { body: { readings: [] } });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(cardNamed("U1").queryByRole("group", deviceControls)).toBeNull();
  } finally {
    jest.useRealTimers();
  }
});

test("a failed poll keeps the binding revision but invalidates every configured reading", async () => {
  jest.useFakeTimers();
  try {
    const api = workshop();
    api.route(route, {
      body: {
        readings: [
          {
            printer_id: "1",
            revision: "meter-revision",
            plug_state: { state: "on", unit: null },
            power: { state: "9", unit: "W" },
            energy: { state: "42", unit: "kWh" },
          },
        ],
      },
    });
    const { result } = renderHook(usePowerReadings);
    await act(async () => {});
    api.route(route, { status: 503 });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(result.current.readings?.get("1")).toEqual({
      printer_id: "1",
      revision: "meter-revision",
      plug_state: { state: "unavailable", unit: null },
      power: { state: "unavailable", unit: null },
      energy: { state: "unavailable", unit: null },
    });
  } finally {
    jest.useRealTimers();
  }
});

test("a manual refresh supersedes a pending poll and reads the new plug state", async () => {
  const api = workshop();
  let finishPoll = () => {};
  api.route(route, () => {
    return new Promise((resolve) => {
      finishPoll = () => {
        resolve({ body: { readings: [{ printer_id: "1", plug_state: { state: "off", unit: null } }] } });
      };
    });
  });
  const { result } = renderHook(usePowerReadings);

  api.route(route, { body: { readings: [{ printer_id: "1", plug_state: { state: "on", unit: null } }] } });
  await act(async () => result.current.refresh());
  expect(result.current.readings?.get("1")?.plug_state?.state).toBe("on");

  await act(async () => finishPoll());
  expect(result.current.readings?.get("1")?.plug_state?.state).toBe("on");
});
