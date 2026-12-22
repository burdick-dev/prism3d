import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import type { Calibration, Result } from "../data";
import { PlateCheck } from "../plate-check";

export const path = "/api/printers/atlas/plate-check";
export const post = `POST ${path}`;
export const empty: Calibration = {
  name: "Atlas",
  revision: "first",
  area: null,
  references: [],
  trigger: null,
  pre_print_enabled: false,
};
export const preview = { image: "data:image/jpeg;base64,/9j/2Q==", token: "photo" };
export const day = { id: "day", name: "Daylight", image: "data:image/jpeg;base64,/9j/4A==" };
export const light = { id: "lit", name: "Enclosure light", image: "data:image/jpeg;base64,/9j/4Q==" };
export const calibrated: Calibration = {
  name: "Atlas",
  revision: "second",
  area: [
    [0.25, 0.25],
    [0.75, 0.25],
    [0.9, 0.9],
    [0.1, 0.9],
  ],
  references: [day, light],
  trigger: null,
  pre_print_enabled: false,
};
export const result: Result = {
  image: "data:image/jpeg;base64,/9j/2w==",
  verdict: "change",
  reference_id: light.id,
  ratio: 0.171,
  marks: [4202, 4203, 4363],
};

export const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
export const confirm = () =>
  screen.getByRole<HTMLInputElement>("checkbox", { name: "I inspected the plate and it is empty." });
export const nameField = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Reference name" });

export async function visit(body = calibrated) {
  const api = fakeApi({ [`GET ${path}`]: { body } });
  const user = userEvent.setup();
  const view = render(<PlateCheck printerId="atlas" />);
  await screen.findByRole("button", { name: "Calibration" });
  return { api, user, view, click: (name: string) => user.click(button(name)) };
}
