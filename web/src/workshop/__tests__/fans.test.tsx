import { describe, expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { type Details, noDetails } from "../data/details";
import type { Printer } from "../data/printers";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { printer, u1Model } from "./fixtures";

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

const setter = (name: string) => screen.queryByRole("dialog", { name });

describe("setting a fan's speed", () => {
  test("pressing a fan opens its setter while printing, and the card shows the new speed", async () => {
    const user = userEvent.setup();
    const api = workshop();
    await user.click(await screen.findByRole("button", { name: /^Part/ }));
    const shown = within(setter("Set part fan speed") as HTMLElement);
    expect(shown.getAllByRole("button").map((button) => button.textContent)).toEqual([
      "Off",
      "50%",
      "75%",
      "100%",
      "Set",
    ]);
    expect(shown.getByText("The slicer may change this again at the next layer.")).toBeTruthy();
    await user.click(shown.getByRole("button", { name: "75%" }));
    expect(api.sent("POST", "/api/printers/1/controls")[0].body).toEqual({
      control: "set_fan",
      fan: "1",
      percent: 75,
    });
    await waitFor(() => expect(setter("Set part fan speed")).toBeNull());
    expect((await screen.findByRole("button", { name: /^Part/ })).textContent).toBe("Part75%");
  });

  test("a custom speed is sent as a whole percent", async () => {
    const user = userEvent.setup();
    const api = workshop();
    await user.click(await screen.findByRole("button", { name: /^Auxiliary/ }));
    const shown = within(setter("Set auxiliary fan speed") as HTMLElement);
    await user.type(shown.getByLabelText("Custom fan speed in percent"), "33.4");
    await user.click(shown.getByRole("button", { name: "Set" }));
    expect(api.sent("POST", "/api/printers/1/controls")[0].body).toEqual({
      control: "set_fan",
      fan: "2",
      percent: 33,
    });
  });

  test("a refusal stays in the setter and says why", async () => {
    const user = userEvent.setup();
    workshop({}, { status: 422, body: { error: "fan" } });
    await user.click(await screen.findByRole("button", { name: /^Part/ }));
    await user.click(screen.getByRole("button", { name: "Off" }));
    const shown = within(setter("Set part fan speed") as HTMLElement);
    expect((await shown.findByRole("alert")).textContent).toBe(notices.noFan("H2C"));
  });

  test("a fan the firmware runs says auto and does not open", async () => {
    workshop();
    const heatbreak = await screen.findByText("Heatbreak");
    expect(within(heatbreak.parentElement as HTMLElement).getByText("auto")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Heatbreak/ })).toBeNull();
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
    expect(api.sent("POST", "/api/printers/1/controls")[0].body).toEqual({ control: "set_air_duct", mode: 1 });
    await waitFor(() => expect(mode("Heating").getAttribute("aria-pressed")).toBe("true"));
  });

  test("choosing the current mode sends nothing", async () => {
    const user = userEvent.setup();
    const api = workshop({ job_state: "standby" });
    await user.click(await screen.findByRole("button", { name: "Air duct: Cooling" }));
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
  });

  test("while printing, choosing another mode says it can be switched when idle, and sends nothing", async () => {
    const user = userEvent.setup();
    const api = workshop();
    await user.click(await screen.findByRole("button", { name: "Air duct: Heating" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.airDuctIdleOnly);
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
