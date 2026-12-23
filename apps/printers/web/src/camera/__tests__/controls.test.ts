import { expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { render } from "lit";
import { printerFixture as printer } from "../../fleet-data/__tests__/printer-fixture";
import type { Control } from "../../fleet-data/printers";
import { cameraButton } from "../controls";
import { feedLight } from "../types";

test("the card camera button reports whether its feed is open and asks the caller to toggle", () => {
  const host = document.createElement("div");
  const screen = within(host);
  let open = false;
  const draw = () => render(cameraButton("Atlas", open, toggle), host);
  function toggle() {
    open = !open;
    draw();
  }
  draw();
  fireEvent.click(screen.getByRole("button", { name: "Camera on Atlas", pressed: false }));
  const watching = screen.getByRole("button", { name: "Camera on Atlas", pressed: true });
  fireEvent.click(watching);
  expect(screen.getByRole("button", { name: "Camera on Atlas", pressed: false })).toBe(watching);
});

test("the camera light requests the opposite of the confirmed printer light state", () => {
  const commands: Control[] = [];
  const toggle = (command: Control) => commands.push(command);
  const off = feedLight(printer({ light_on: false }), toggle);
  const on = feedLight(printer({ light_on: true }), toggle);
  expect(off?.on).toBe(false);
  expect(on?.on).toBe(true);
  expect(on?.disabled).toBe(false);
  off?.onToggle();
  on?.onToggle();
  expect(commands).toEqual(["light_on", "light_off"]);
});
