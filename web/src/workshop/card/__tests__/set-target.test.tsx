import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer } from "../../__tests__/fixtures";
import { fanChoices } from "../../data/presets";
import { setFan } from "../../data/printer-api";
import { notices } from "../../data/requests";
import { SetTarget } from "../set-target";

test("closing the standalone speed setter drops a refused draft and reopens at the current speed", async () => {
  const user = userEvent.setup();
  const controls = "POST /api/printers/1/controls";
  const api = fakeApi({ [controls]: { status: 422, body: { error: "out_of_range" } } });
  const speed = (reading: number) => (
    <SetTarget
      name="Set speed"
      unit="%"
      reading={reading}
      choices={fanChoices(reading)}
      onSet={(value) => setFan(printer(), "part", value)}
      onDone={() => view.unmount()}
    />
  );
  const view = render(speed(40));
  const toggle = screen.getByRole("button", { name: "Set speed", expanded: false });
  await user.click(toggle);
  const field = screen.getByRole("spinbutton", { name: "Fan speed in percent" });
  expect(field).toHaveProperty("value", "40");
  await user.clear(field);
  await user.type(field, "101");
  await user.click(screen.getByRole("button", { name: "Set to 101%" }));
  expect((await screen.findByRole("alert")).textContent).toBe(notices.fanOutOfRange);
  view.rerender(speed(50));
  expect(field).toHaveProperty("value", "101");

  await user.click(toggle);
  expect(screen.queryByRole("spinbutton")).toBeNull();
  await user.click(toggle);
  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("spinbutton")).toHaveProperty("value", "50");
  expect(screen.queryByRole("button", { name: /^Set to/ })).toBeNull();

  api.route(controls, { status: 204 });
  await user.click(screen.getByRole("button", { name: "75%" }));
  await user.click(screen.getByRole("button", { name: "Set to 75%" }));
  expect(screen.queryByRole("button", { name: "Set speed" })).toBeNull();
  expect(api.sent("POST", "/api/printers/1/controls").at(-1)?.body).toEqual({
    control: "set_fan",
    fan: "part",
    percent: 75,
  });
});
