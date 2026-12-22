import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { type Details, noDetails } from "../data/details";
import type { Printer } from "../data/printers";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { history, printer, u1Model } from "./fixtures";

/** An H2C, with two fans a person sets, the firmware's heatbreak fan, and an air duct. */
const details: Details = {
  ...noDetails,
  fans: [
    { label: "Part", percent: 0, id: "1" },
    { label: "Auxiliary", percent: 40, id: "2" },
    { label: "Heatbreak", percent: 100 },
  ],
  air_duct: { mode: 0, modes: [0, 1] },
};

type Answer = { status: number; body?: unknown };

/**
 * The workshop with one H2C, printing unless told otherwise. A control the printer accepts
 * changes the fan or duct it names; `answer` refuses instead.
 */
function workshop(overrides: Partial<Printer> = {}, answer?: Answer) {
  let current = printer({ name: "H2C", job_state: "printing", details, ...overrides });
  const api = fakeApi({
    "GET /api/printers": () => ({ body: [current] }),
    "GET /api/printer-models": { body: [u1Model] },
    "GET /api/printers/1/history": { body: history() },
    "POST /api/printers/1/controls": (sent) => {
      if (answer) return answer;
      const body = sent.body as { control: string; fan?: string; percent?: number; mode?: number };
      const shown = current.details ?? details;
      current = {
        ...current,
        details:
          body.control === "set_fan"
            ? {
                ...shown,
                fans: shown.fans.map((fan) => (fan.id === body.fan ? { ...fan, percent: body.percent ?? 0 } : fan)),
              }
            : { ...shown, air_duct: shown.air_duct && { ...shown.air_duct, mode: body.mode ?? 0 } },
      };
      return { status: 204 };
    },
  });
  render(<WorkshopScreen />);
  return api;
}

const panel = (name: string) => screen.queryByRole("dialog", { name });

/** Opens a fan's panel and its Details, which hold the speed setter straight away. */
async function openSpeed(user: ReturnType<typeof userEvent.setup>, fan: RegExp, title: string) {
  await user.click(await screen.findByRole("button", { name: fan }));
  const shown = within(panel(title) as HTMLElement);
  await user.click(shown.getByText("Details"));
  expect(shown.queryByRole("button", { name: "Set speed" })).toBeNull();
  expect(shown.getByRole("form", { name: "Set speed" })).toBeTruthy();
  return shown;
}

describe("setting a fan's speed", () => {
  test("pressing a fan opens its panel while printing, and the card shows the new speed", async () => {
    const user = userEvent.setup();
    const api = workshop();
    const shown = await openSpeed(user, /^Part/, "Part fan");
    expect(shown.getByText("0%", { selector: "strong" })).toBeTruthy();
    const chips = ["Off", "50%", "75%", "100%"].map((name) => shown.getByRole("button", { name }));
    expect(chips.map((chip) => chip.getAttribute("aria-pressed"))).toEqual(["true", "false", "false", "false"]);
    expect(shown.getByText("The slicer may change this again at the next layer.")).toBeTruthy();
    await user.click(shown.getByRole("button", { name: "75%" }));
    await user.click(shown.getByRole("button", { name: "Set to 75%" }));
    expect(nth(api.sent("POST", "/api/printers/1/controls"), 0).body).toEqual({
      control: "set_fan",
      fan: "1",
      percent: 75,
    });
    await waitFor(() => expect(panel("Part fan")).toBeNull());
    expect((await screen.findByRole("button", { name: /^Part/ })).textContent).toBe("Part75%");
  });

  test("a typed speed is sent as a whole percent, and the stepper stays within 0 to 100", async () => {
    const user = userEvent.setup();
    const api = workshop();
    const shown = await openSpeed(user, /^Auxiliary/, "Auxiliary fan");
    const field = shown.getByLabelText("Fan speed in percent");
    expect((field as HTMLInputElement).value).toBe("40");
    expect(shown.getByText("Custom")).toBeTruthy();
    await user.clear(field);
    await user.type(field, "98");
    await user.click(shown.getByRole("button", { name: "Raise by 5%" }));
    expect((field as HTMLInputElement).value).toBe("100");
    await user.clear(field);
    await user.type(field, "33.4");
    await user.click(shown.getByRole("button", { name: "Set to 33%" }));
    expect(nth(api.sent("POST", "/api/printers/1/controls"), 0).body).toEqual({
      control: "set_fan",
      fan: "2",
      percent: 33,
    });
  });

  test("a refusal stays in the panel and says why", async () => {
    const user = userEvent.setup();
    workshop({}, { status: 422, body: { error: "fan" } });
    const shown = await openSpeed(user, /^Part/, "Part fan");
    await user.click(shown.getByRole("button", { name: "50%" }));
    await user.click(shown.getByRole("button", { name: "Set to 50%" }));
    expect((await shown.findByRole("alert")).textContent).toBe(notices.noFan("H2C"));
    expect(panel("Part fan")).toBeTruthy();
  });

  test("a fan the firmware runs says auto, and its panel has the graph but no Set speed", async () => {
    const user = userEvent.setup();
    const api = workshop();
    const heatbreak = await screen.findByRole("button", { name: /^Heatbreak/ });
    expect(within(heatbreak).getByText("auto")).toBeTruthy();
    await user.click(heatbreak);
    const shown = within(panel("Heatbreak fan") as HTMLElement);
    expect(shown.getByText("Auto")).toBeTruthy();
    expect(await shown.findByRole("table", { name: "Heatbreak fan history" })).toBeTruthy();
    expect(shown.queryByText("Details")).toBeNull();
    expect(api.sent("GET", "/api/printers/1/history").length).toBeGreaterThan(0);
  });

  test("a fan the print runs says so in its panel", async () => {
    const user = userEvent.setup();
    workshop();
    await user.click(await screen.findByRole("button", { name: /^Part/ }));
    expect(within(panel("Part fan") as HTMLElement).getByText("Auto · set by the print")).toBeTruthy();
  });
});

describe("the air duct", () => {
  const mode = (name: string) => screen.getByRole("button", { name: `Air duct: ${name}` });

  test("shows its mode, and switches to another while the printer is idle", async () => {
    const user = userEvent.setup();
    const api = workshop({ job_state: "standby" });
    expect((await screen.findByRole("button", { name: "Air duct: Cooling" })).getAttribute("aria-pressed")).toBe(
      "true",
    );
    expect(mode("Heating").getAttribute("aria-pressed")).toBe("false");
    await user.click(mode("Heating"));
    expect(nth(api.sent("POST", "/api/printers/1/controls"), 0).body).toEqual({ control: "set_air_duct", mode: 1 });
    await waitFor(() => expect(mode("Heating").getAttribute("aria-pressed")).toBe("true"));
  });

  test("choosing the current mode sends nothing", async () => {
    const user = userEvent.setup();
    const api = workshop({ job_state: "standby" });
    await user.click(await screen.findByRole("button", { name: "Air duct: Cooling" }));
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
  });

  test("while printing, both modes explain the lock before interaction and cannot send a change", async () => {
    const user = userEvent.setup();
    const api = workshop();
    const reason = "The air duct can be switched when the printer is idle.";
    expect(await screen.findByText(reason)).toBeTruthy();
    for (const name of ["Cooling", "Heating"]) {
      const button = screen.getByRole("button", { name: `Air duct: ${name}`, description: reason });
      expect(button.getAttribute("aria-disabled")).toBe("true");
    }
    await user.click(mode("Heating"));
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
    expect(mode("Cooling").getAttribute("aria-pressed")).toBe("true");
  });

  test("a refusal shows under it", async () => {
    const user = userEvent.setup();
    workshop({ job_state: "standby" }, { status: 409, body: { error: "printing" } });
    await user.click(await screen.findByRole("button", { name: "Air duct: Heating" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.airDuctIdleOnly);
  });

  test("a duct is offered even when the printer lists no fans", async () => {
    workshop({ job_state: "standby", details: { ...details, fans: [] } });
    expect(await screen.findByRole("button", { name: "Air duct: Cooling" })).toBeTruthy();
  });

  test("a printer without an air duct shows no control", async () => {
    workshop({ details: { ...details, air_duct: null } });
    await screen.findByRole("button", { name: /^Part/ });
    expect(screen.queryByRole("button", { name: /^Air duct/ })).toBeNull();
  });
});

describe("the air duct in the chamber's panel", () => {
  async function openChamber(user: ReturnType<typeof userEvent.setup>) {
    await user.click(await screen.findByRole("button", { name: /^Chamber/ }));
    return within(screen.getByRole("dialog", { name: "Chamber" }));
  }

  test("shows its mode as one switch, and flips it with a tap while the printer is idle", async () => {
    const user = userEvent.setup();
    const api = workshop({ job_state: "standby", chamber_temp: 41 });
    const chamber = await openChamber(user);
    expect(chamber.getByText("Air duct · Exhaust")).toBeTruthy();
    expect(chamber.getByText("Cooling: venting chamber air out")).toBeTruthy();
    await user.click(chamber.getByRole("button", { name: "Air duct: Exhaust" }));
    expect(nth(api.sent("POST", "/api/printers/1/controls"), 0).body).toEqual({ control: "set_air_duct", mode: 1 });
    expect(await chamber.findByRole("button", { name: "Air duct: Recirculate" })).toBeTruthy();
    expect(chamber.getByText("Heating: keeping warm air in")).toBeTruthy();
  });

  test("while printing, a tap says it can be switched when idle, and sends nothing", async () => {
    const user = userEvent.setup();
    const api = workshop({ chamber_temp: 41 });
    const chamber = await openChamber(user);
    await user.click(chamber.getByRole("button", { name: "Air duct: Exhaust" }));
    expect((await chamber.findByRole("alert")).textContent).toBe(notices.airDuctIdleOnly);
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
  });

  test("a mode that is neither is shown by its number, and a tap switches to one the printer offers", async () => {
    const user = userEvent.setup();
    const api = workshop({
      job_state: "standby",
      chamber_temp: 41,
      details: { ...details, air_duct: { mode: 2, modes: [0, 1] } },
    });
    const chamber = await openChamber(user);
    expect(chamber.getByText("Air duct · Mode 2")).toBeTruthy();
    await user.click(chamber.getByRole("button", { name: "Air duct: Mode 2" }));
    expect(nth(api.sent("POST", "/api/printers/1/controls"), 0).body).toEqual({ control: "set_air_duct", mode: 0 });
  });

  test("a refusal shows under the switch, which keeps its mode", async () => {
    const user = userEvent.setup();
    workshop({ job_state: "standby", chamber_temp: 41 }, { status: 409, body: { error: "printing" } });
    const chamber = await openChamber(user);
    await user.click(chamber.getByRole("button", { name: "Air duct: Exhaust" }));
    expect((await chamber.findByRole("alert")).textContent).toBe(notices.airDuctIdleOnly);
    expect(chamber.getByRole("button", { name: "Air duct: Exhaust" })).toBeTruthy();
  });
});
