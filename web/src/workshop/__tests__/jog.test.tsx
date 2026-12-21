import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, waitFor, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { type Motion, noDetails } from "../data/details";
import type { Printer } from "../data/printers";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { printer, u1Model } from "./fixtures";

const homed: Motion = { homed: "xyz", can_extrude: false, extrude_from: 170, steps: [1, 10, 50] };

type Answer = { status: number; body?: unknown };

/** The workshop with one idle printer that reports `motion`; Home homes it, unless `answer` refuses. */
function workshop(motion: Motion | null, overrides: Partial<Printer> = {}, answer?: Answer) {
  let current = printer({ name: "X1C", job_state: "standby", details: { ...noDetails, motion }, ...overrides });
  const api = fakeApi({
    "GET /api/printers": () => ({ body: [current] }),
    "GET /api/printer-models": { body: [u1Model] },
    "POST /api/printers/1/controls": (sent) => {
      if (answer) return answer;
      if ((sent.body as { control: string }).control === "home" && current.details?.motion) {
        current = { ...current, details: { ...current.details, motion: { ...current.details.motion, homed: "xyz" } } };
      }
      return { status: 204 };
    },
  });
  render(<WorkshopScreen />);
  return api;
}

async function openPanel() {
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Move" }));
  return { user, panel: within(screen.getByRole("dialog", { name: "Move the toolhead" })) };
}

const sentControls = (api: ReturnType<typeof fakeApi>) =>
  api.sent("POST", "/api/printers/1/controls").map((request) => request.body);

describe("the Move button", () => {
  test("shows only while the printer is idle, on a printer Prism3D can jog", async () => {
    workshop(homed, { job_state: "printing" });
    await screen.findByText("X1C");
    expect(screen.queryByRole("button", { name: "Move" })).toBeNull();
  });

  test("is not offered for a printer that reports no motion", async () => {
    workshop(null);
    await screen.findByText("X1C");
    expect(screen.queryByRole("button", { name: "Move" })).toBeNull();
  });
});

describe("jogging the toolhead", () => {
  test("until the printer is homed only Home is offered, and homing opens the arrows", async () => {
    const api = workshop({ ...homed, homed: "" });
    const { user, panel } = await openPanel();
    expect(panel.getByText(notices.notHomed)).toBeTruthy();
    for (const name of ["Y plus", "X minus", "X plus", "Y minus", "Z up", "Z down"]) {
      expect((panel.getByRole("button", { name }) as HTMLButtonElement).disabled).toBe(true);
    }
    await user.click(panel.getByRole("button", { name: "Home" }));
    expect(sentControls(api)).toEqual([{ control: "home" }]);
    await waitFor(() =>
      expect((screen.getByRole("button", { name: "X plus" }) as HTMLButtonElement).disabled).toBe(false),
    );
    expect(screen.queryByText(notices.notHomed)).toBeNull();
  });

  test("each arrow sends one move of the chosen step along its axis", async () => {
    const api = workshop(homed);
    const { user, panel } = await openPanel();
    expect(panel.getByRole("button", { name: "10" }).getAttribute("aria-pressed")).toBe("true");
    await user.click(panel.getByRole("button", { name: "Z up" }));
    await user.click(panel.getByRole("button", { name: "1" }));
    await user.click(panel.getByRole("button", { name: "X minus" }));
    await user.click(panel.getByRole("button", { name: "50" }));
    await user.click(panel.getByRole("button", { name: "Y plus" }));
    await waitFor(() =>
      expect(sentControls(api)).toEqual([
        { control: "jog", axis: "z", distance: 10 },
        { control: "jog", axis: "x", distance: -1 },
        { control: "jog", axis: "y", distance: 50 },
      ]),
    );
  });

  test("while a move is on its way, the arrows and Home say so and a press sends nothing more", async () => {
    let answer: (reply: Answer) => void = () => {};
    const api = workshop(homed);
    api.route("POST /api/printers/1/controls", () => new Promise<Answer>((resolve) => (answer = resolve)));
    const { user, panel } = await openPanel();
    await user.click(panel.getByRole("button", { name: "X plus" }));
    await waitFor(() => expect(panel.getByRole("button", { name: "Home" }).getAttribute("aria-disabled")).toBe("true"));
    expect(panel.getByRole("button", { name: "X plus" }).getAttribute("aria-disabled")).toBe("true");
    await user.click(panel.getByRole("button", { name: "Y plus" }));
    answer({ status: 204 });
    await waitFor(() => expect(panel.getByRole("button", { name: "Home" }).getAttribute("aria-disabled")).toBeNull());
    expect(sentControls(api)).toEqual([{ control: "jog", axis: "x", distance: 10 }]);
  });

  test("extruding waits for a hot nozzle and says the temperature it needs", async () => {
    const api = workshop(homed);
    const { panel } = await openPanel();
    expect(panel.getByText("Extrude and retract need the nozzle at 170° or more.")).toBeTruthy();
    expect((panel.getByRole("button", { name: "Extrude" }) as HTMLButtonElement).disabled).toBe(true);
    expect((panel.getByRole("button", { name: "Retract" }) as HTMLButtonElement).disabled).toBe(true);
    expect(sentControls(api)).toEqual([]);
  });

  test("with a hot nozzle, Retract and Extrude move the filament back and forward", async () => {
    const api = workshop({ ...homed, can_extrude: true });
    const { user, panel } = await openPanel();
    expect(panel.queryByText(/Extrude and retract need/)).toBeNull();
    await user.click(panel.getByRole("button", { name: "Retract" }));
    await user.click(panel.getByRole("button", { name: "Extrude" }));
    await waitFor(() =>
      expect(sentControls(api)).toEqual([
        { control: "jog", axis: "e", distance: -10 },
        { control: "jog", axis: "e", distance: 10 },
      ]),
    );
  });

  test("a printer that takes only 1 and 10 mm steps offers only those", async () => {
    workshop({ ...homed, steps: [1, 10] });
    const { panel } = await openPanel();
    expect(
      within(panel.getByRole("group", { name: "Step (mm)" }))
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["1", "10"]);
  });

  test("a refusal shows in the panel, and Escape closes it and returns to Move", async () => {
    workshop(homed, {}, { status: 422, body: { error: "out_of_range" } });
    const { user, panel } = await openPanel();
    await user.click(panel.getByRole("button", { name: "Z down" }));
    expect((await panel.findByRole("alert")).textContent).toBe(notices.outOfBounds);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "Move the toolhead" })).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Move" }));
  });
});
