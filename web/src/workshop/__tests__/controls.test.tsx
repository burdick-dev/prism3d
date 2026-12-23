import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { printer, u1Model } from "./fixtures";
import { workshop } from "./workshop-api";

describe("controlling a printer", () => {
  /** A printer whose job and light follow the controls the screen sends. */
  function live(state: Partial<ReturnType<typeof printer>> = {}) {
    let current = printer({ name: "U1", job_state: "printing", job_name: "bracket.gcode", light_on: false, ...state });
    const api = fakeApi({
      "GET /api/printers": () => ({ body: [current] }),
      "GET /api/printer-models": { body: [u1Model] },
      "POST /api/printers/1/controls": (sent) => {
        const control = (sent.body as { control: string }).control;
        const next: Record<string, Partial<typeof current>> = {
          pause: { job_state: "paused" },
          resume: { job_state: "printing" },
          stop: { job_state: "cancelled", job_ended_at: 1_700_000_000 },
          light_on: { light_on: true },
          light_off: { light_on: false },
        };
        current = { ...current, ...next[control] };
        return { status: 204 };
      },
      "POST /api/printers/1/plate-cleared": () => {
        current = { ...current, plate_cleared: true };
        return { status: 204 };
      },
    });
    render(<WorkshopScreen />);
    return api;
  }

  test("pausing shows Resume once the printer has paused", async () => {
    live();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Pause" }));
    expect(await screen.findByRole("button", { name: "Resume" })).toBeTruthy();
  });

  test("stopping asks first, and keeping the print sends nothing", async () => {
    const api = live();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    const dialog = screen.getByRole("alertdialog", { name: "Stop the print on U1?" });
    const keep = within(dialog).getByRole("button", { name: "Keep printing" });
    expect(document.activeElement).toBe(keep);
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Pause" }).disabled).toBe(false);
  });

  test("a confirmed stop shows Stopped, not Failed, and the controls go away", async () => {
    live();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Stop print" }));
    expect(await screen.findByText("Stopped")).toBeTruthy();
    expect(screen.queryByText("Failed")).toBeNull();
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  });

  test("after a stop, Plate cleared returns the card to Idle", async () => {
    const api = live();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Stop print" }));
    expect(await screen.findByText("Clear the plate before the next print")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Plate cleared" }));
    expect(api.sent("POST", "/api/printers/1/plate-cleared").map((sent) => sent.body)).toEqual([
      { ended_at: 1_700_000_000 },
    ]);
    expect(await screen.findByText("Ready to print")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Plate cleared" })).toBeNull();
  });

  test("tapping the bulb turns the light on without opening a tooltip", async () => {
    live({ job_state: "standby" });
    const user = userEvent.setup();
    const light = await screen.findByRole("switch", { name: "Light on U1", checked: false });
    await user.pointer({ keys: "[TouchA]", target: light });
    await screen.findByRole("switch", { name: "Light on U1", checked: true });
    expect(screen.queryAllByRole("tooltip")).toHaveLength(0);
  });

  test("a stop the printer refuses stays in the dialog and says why", async () => {
    const api = workshop([printer({ name: "U1", job_state: "printing" })]);
    api.route("POST /api/printers/1/controls", { status: 409, body: { error: "refused" } });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    const dialog = screen.getByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Stop print" }));
    expect((await within(dialog).findByRole("alert")).textContent).toBe(notices.controlRefused("U1"));
  });

  test("a printer that does not answer is reported on the workshop", async () => {
    const api = workshop([printer({ name: "U1", job_state: "printing" })]);
    api.route("POST /api/printers/1/controls", { status: 503, body: { error: "unreachable" } });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: "Pause" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.noAnswer("U1"));
  });
});

describe("setting a temperature from the screen", () => {
  test("sends the heater and target, and closes the panel once the printer accepts it", async () => {
    let current = printer({
      name: "U1",
      job_state: "standby",
      toolheads: [{ label: "T1", temperature: 24, target: 0, active: false }],
      settable: ["T1", "bed"],
    });
    const api = fakeApi({
      "GET /api/printers": () => ({ body: [current] }),
      "GET /api/printer-models": { body: [u1Model] },
      "POST /api/printers/1/controls": (sent) => {
        const { target } = sent.body as { target: number };
        current = { ...current, toolheads: [{ ...nth(current.toolheads, 0), target }] };
        return { status: 204 };
      },
    });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: /^Nozzle/ }));
    const panel = within(screen.getByRole("dialog", { name: "Nozzle" }));
    await user.click(panel.getByText("Details and Set temperature"));
    await user.click(panel.getByRole("button", { name: "PLA 220°" }));
    await user.click(panel.getByRole("button", { name: "Heat to 220°" }));
    expect(nth(api.sent("POST", "/api/printers/1/controls"), 0).body).toEqual({
      control: "set_temperature",
      heater: "T1",
      target: 220,
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});
