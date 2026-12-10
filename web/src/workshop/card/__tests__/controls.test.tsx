import { describe, expect, mock, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { printer } from "../../__tests__/fixtures";
import type { Printer } from "../../data/printers";
import { CardControls } from "../controls";

function controls(state: Partial<Printer>, busy = false) {
  const onControl = mock((_: string) => {});
  const onStop = mock(() => {});
  render(
    <CardControls printer={printer({ name: "U1", ...state })} busy={busy} onControl={onControl} onStop={onStop} />,
  );
  return { onControl, onStop };
}

const names = () => screen.queryAllByRole("button").map((button) => button.textContent);

describe("the card controls", () => {
  test("a printing printer offers Pause and Stop", () => {
    controls({ job_state: "printing" });
    expect(names()).toEqual(["Pause", "Stop"]);
  });

  test("a paused printer offers Resume and Stop", () => {
    controls({ job_state: "paused" });
    expect(names()).toEqual(["Resume", "Stop"]);
  });

  test("an idle printer with a light offers only the light", () => {
    controls({ job_state: "standby", light_on: false });
    expect(names()).toEqual([]);
    expect(screen.getByRole("switch", { name: "Light on U1" })).toBeTruthy();
  });

  test("an offline printer keeps its job's controls, disabled until it is back, and no light", () => {
    controls({ status: "unavailable", job_state: "printing", light_on: true });
    expect(names()).toEqual(["Pause", "Stop"]);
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
