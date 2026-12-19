import { describe, expect, mock, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer, x1cModel } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { type Axis, home, jog } from "../../data/printer-api";
import type { Printer } from "../../data/printers";
import { CardControls } from "../controls";

function controls(state: Partial<Printer>, busy = false) {
  const onControl = mock((_: string) => {});
  const onStop = mock(() => {});
  render(<CardControls printer={printer({ name: "U1", ...state })} actions={{ busy, onControl, onStop }} />);
  return { onControl, onStop };
}

const buttonText = () => screen.queryAllByRole("button").map((button) => button.textContent);

test("an open Move panel is hidden if the printer switches to monitoring only", async () => {
  const user = userEvent.setup();
  const path = "/api/printers/1/controls";
  const api = fakeApi({ [`POST ${path}`]: { status: 204 } });
  const shown = printer({
    model: x1cModel,
    developer_mode: "on",
    bambu_controls: "verified",
    details: { ...noDetails, motion: { homed: "xyz", can_extrude: false, steps: [1, 10] } },
  });
  const actions = {
    busy: false,
    onControl() {},
    onStop() {},
    onHome: () => home(shown),
    onJog: (axis: Axis, distance: number) => jog(shown, axis, distance),
  };
  const { rerender } = render(<CardControls printer={shown} actions={actions} />);
  const move = screen.getByRole<HTMLButtonElement>("button", { name: "Move" });
  const dialog = { name: "Move the toolhead" };
  await user.click(move);
  await user.click(within(screen.getByRole("dialog", dialog)).getByRole("button", { name: "1" }));

  rerender(<CardControls printer={{ ...shown, developer_mode: "off" }} actions={actions} />);
  expect(move.disabled).toBe(true);
  expect(move.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryAllByRole("dialog", dialog)).toHaveLength(0);
  await user.click(move);
  expect(api.sent("POST", path)).toEqual([]);

  rerender(<CardControls printer={shown} actions={actions} />);
  const panel = within(screen.getByRole("dialog", dialog));
  await user.click(panel.getByRole("button", { name: "X plus" }));
  expect(api.sent("POST", path).map(({ body }) => body)).toEqual([{ control: "jog", axis: "x", distance: 1 }]);
});

describe("the card controls", () => {
  test("a printing printer offers an icon-only Pause and a labeled Stop", () => {
    controls({ job_state: "printing" });
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
    expect(buttonText()).toEqual(["", "Stop"]);
  });

  test("a paused printer offers an icon-only Resume and a labeled Stop", () => {
    controls({ job_state: "paused" });
    expect(screen.getByRole("button", { name: "Resume" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
    expect(buttonText()).toEqual(["", "Stop"]);
  });

  test("an idle printer with a light offers only the light", () => {
    controls({ job_state: "standby", light_on: false });
    expect(buttonText()).toEqual([]);
    expect(screen.getByRole("switch", { name: "Light on U1", checked: false }).textContent).toBe("");
  });

  test("an offline printer keeps its job's controls, disabled until it is back, and no light", () => {
    controls({ status: "unavailable", job_state: "printing", light_on: true });
    expect(screen.getByRole("button", { name: "Pause" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
    for (const button of screen.getAllByRole("button")) expect((button as HTMLButtonElement).disabled).toBe(true);
    expect(screen.queryByRole("switch")).toBeNull();
  });

  test("Pause and Resume send their control, and Stop asks first", async () => {
    const user = userEvent.setup();
    const { onControl, onStop } = controls({ job_state: "printing" });
    await user.click(screen.getByRole("button", { name: "Pause" }));
    await user.click(screen.getByRole("button", { name: "Stop" }));
    expect(onControl.mock.calls).toEqual([["pause"]]);
    expect(onStop).toHaveBeenCalledTimes(1);
  });

  test("the light switch shows its state and sends the opposite", async () => {
    const user = userEvent.setup();
    const { onControl } = controls({ light_on: true });
    const light = screen.getByRole("switch", { name: "Light on U1" });
    expect(light.getAttribute("aria-checked")).toBe("true");
    await user.click(light);
    expect(onControl.mock.calls).toEqual([["light_off"]]);
  });

  test("nothing can be pressed while a control is running", () => {
    controls({ job_state: "printing", light_on: false }, true);
    for (const control of [...screen.getAllByRole("button"), screen.getByRole("switch")]) {
      expect((control as HTMLButtonElement).disabled).toBe(true);
    }
  });
});

describe("icon action tooltips", () => {
  test("keyboard focus reveals the Pause tooltip and Escape dismisses it without moving focus", async () => {
    controls({ job_state: "printing" });
    const user = userEvent.setup();
    const pause = screen.getByRole("button", { name: "Pause" });
    expect(screen.queryByRole("tooltip")).toBeNull();

    await user.tab();
    expect(document.activeElement).toBe(pause);
    expect(screen.getByRole("tooltip").textContent).toBe("Pause print");
    expect(pause.getAttribute("aria-describedby")).toBe(screen.getByRole("tooltip").id);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(document.activeElement).toBe(pause);
  });

  test("hovering over the unlit bulb describes the action without changing its state", async () => {
    const { onControl } = controls({ job_state: "standby", light_on: false });
    const user = userEvent.setup();
    const light = screen.getByRole("switch", { name: "Light on U1", checked: false });
    await user.hover(light);
    const tooltip = screen.getByRole("tooltip");
    expect(tooltip.textContent).toBe("Turn light on");
    await user.hover(tooltip);
    expect(screen.getByRole("tooltip")).toBe(tooltip);
    await user.keyboard("{Escape}");
    expect(screen.queryAllByRole("tooltip")).toHaveLength(0);
    expect(onControl).not.toHaveBeenCalled();
  });

  test("mouse focus left by a click does not keep the tooltip open after a later hover", async () => {
    controls({ job_state: "standby", light_on: false });
    const user = userEvent.setup();
    const light = screen.getByRole("switch", { name: "Light on U1" });
    await user.click(light);
    await user.unhover(light);
    await user.hover(light);
    expect(screen.getByRole("tooltip").textContent).toBe("Turn light on");
    await user.unhover(light);
    expect(screen.queryAllByRole("tooltip")).toHaveLength(0);
  });

  test("a hover after Escape does not reopen the focus tooltip when the pointer leaves", async () => {
    controls({ job_state: "paused" });
    const user = userEvent.setup();
    const resume = screen.getByRole("button", { name: "Resume" });
    await user.tab();
    expect(screen.getByRole("tooltip").textContent).toBe("Resume print");
    await user.keyboard("{Escape}");
    await user.hover(resume);
    expect(screen.getByRole("tooltip").textContent).toBe("Resume print");
    await user.unhover(resume);
    expect(screen.queryAllByRole("tooltip")).toHaveLength(0);
    expect(document.activeElement).toBe(resume);
  });
});
