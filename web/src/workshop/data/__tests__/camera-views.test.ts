import { expect, test } from "bun:test";
import { act, renderHook } from "@testing-library/react";
import type { GlobalWindow } from "happy-dom";
import { printer } from "../../__tests__/fixtures";
import { type SwitchLight, useCameraViews } from "../camera-views";

test("floating a fleet feed replaces a watched float without adopting the fleet feed or operating its light", async () => {
  const sent: string[] = [];
  const switchLight: SwitchLight = async (printer, command) => {
    sent.push(`${printer.id}: ${command}`);
    return true;
  };
  const { result } = renderHook(() => useCameraViews(switchLight));
  await act(() => result.current.toggle(printer({ id: "card", light_on: false })));
  act(() => result.current.float("card"));
  expect(result.current.floating).toBe("card");
  expect(result.current.floatingFromFleet).toBe(false);
  await act(() => result.current.floatFromFleet("tile"));
  expect(result.current.floating).toBe("tile");
  expect(result.current.floatingFromFleet).toBe(true);
  expect(result.current.watching("card")).toBe(true);
  expect(result.current.watching("tile")).toBe(false);
  expect(sent).toEqual(["card: light_on"]);
});

test("a desktop float returns to its still-watched card when the viewport becomes narrow", () => {
  const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
  try {
    const { result } = renderHook(() => useCameraViews(async () => true));
    act(() => result.current.toggle(printer({ id: "card" })));
    act(() => result.current.float("card"));
    expect(result.current.floating).toBe("card");
    act(() => happyDOM.setViewport({ width: 390 }));
    expect(result.current.floating).toBeNull();
    expect(result.current.watching("card")).toBe(true);
    act(() => happyDOM.setViewport({ width: innerWidth }));
    expect(result.current.floating).toBeNull();
  } finally {
    act(() => happyDOM.setViewport({ width: innerWidth }));
  }
});
