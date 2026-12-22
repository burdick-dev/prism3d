import { describe, expect, mock, test } from "bun:test";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import type { Screen } from "../requests";
import { type Device, noDevices, pickIntro } from "../tailnet";
import { TailnetPicker } from "../tailnet-picker";

const path = "/api/filament/spoolman/addresses";
const octopi: Device = {
  id: "n3",
  name: "octopi",
  os: "linux",
  addresses: ["100.70.12.9"],
  online: true,
  last_seen: null,
  listed_as: null,
};
const quiet: Screen = { show: () => {}, hide: () => {}, setError: () => {}, setNotice: () => {} };
const write = <T,>(work: () => Promise<T>) => work();

function picker(devices: Device[], onAdded = mock(async () => {}), onDone = mock(() => {})) {
  render(
    <TailnetPicker devices={devices} busy={false} write={write} screen={quiet} onAdded={onAdded} onDone={onDone} />,
  );
  return { onAdded, onDone };
}

describe("the tailnet picker", () => {
  test("says what an added device does, and closes on Done", () => {
    const { onDone } = picker([octopi]);
    expect(screen.getByText(pickIntro)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(onDone).toHaveBeenCalledTimes(1);
  });

  test("adds a device and reads the devices again", async () => {
    const api = fakeApi({
      [`POST ${path}/tailnet`]: { status: 201, body: { addresses: [] } },
      [`GET ${path}`]: { body: { addresses: [] } },
    });
    const { onAdded } = picker([octopi]);
    fireEvent.click(screen.getByRole("button", { name: "Add octopi" }));
    await waitFor(() => expect(onAdded).toHaveBeenCalledTimes(1));
    expect(nth(api.sent("POST", `${path}/tailnet`), 0).body).toEqual({ device: "n3" });
  });

  test("shows why a device was not added, and does not read again", async () => {
    fakeApi({ [`POST ${path}/tailnet`]: { status: 404, body: { error: "That device is not on the tailnet now." } } });
    const { onAdded } = picker([octopi]);
    fireEvent.click(screen.getByRole("button", { name: "Add octopi" }));
    expect((await screen.findByRole("alert")).textContent).toBe("That device is not on the tailnet now.");
    expect(onAdded).not.toHaveBeenCalled();
  });

  test("offers a listed device no Add, and says when there are no devices", () => {
    picker([{ ...octopi, listed_as: "octopi" }]);
    expect((screen.getByRole("button", { name: "octopi is listed" }) as HTMLButtonElement).disabled).toBe(true);
    picker([]);
    expect(screen.getByText(noDevices)).toBeTruthy();
  });
});
