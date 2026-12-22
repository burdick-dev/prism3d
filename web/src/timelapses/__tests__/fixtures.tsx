import { render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import type { Clip } from "../data";
import { Timelapses } from "../timelapses";

export const path = "/api/printers/timelapses";
export const printers = [
  { id: "atlas", name: "Atlas", mode: "off", bambu: true },
  { id: "bench", name: "Bench", mode: "layers", bambu: false },
];
export const vase: Clip = {
  id: "vase",
  revision: "original/1+2=",
  incomplete: false,
  printer_id: "atlas",
  printer_name: "Atlas",
  name: "Fluted vase",
  kind: "bambu",
  created_at: 1720000000,
  layers: 284,
  duration: 18,
  state: "ready",
  choices: [],
  error: null,
  render: null,
};

export function visit(clips: Clip[], settings = false) {
  const api = fakeApi({ [`GET ${path}`]: { body: { printers, clips } } });
  window.history.replaceState(null, "", settings ? "/timelapses?view=settings" : "/timelapses");
  render(<Timelapses />);
  return { api, user: userEvent.setup() };
}
