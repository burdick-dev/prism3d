import { expect } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { fileText } from "../../../import/__tests__/sample";

export const next = () => button("Next: filaments");
export const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
export const click = (name: string | RegExp) => fireEvent.click(button(name));
export const region = (name: string) => screen.getByRole("region", { name });
export const select = (name: string) => screen.getByRole<HTMLSelectElement>("combobox", { name });
export const radio = (name: string | RegExp) => screen.getByRole<HTMLInputElement>("radio", { name });
export const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);

export function choose(name: string, value: string) {
  fireEvent.change(select(name), { target: { value } });
}

export function enter(name: string, value: string) {
  fireEvent.input(field(name), { target: { value } });
}

export function upload(file = new File([fileText], "spools.csv")) {
  fireEvent.change(screen.getByLabelText(/Choose (a|another) file/), { target: { files: [file] } });
}

export async function previewFile() {
  fireEvent.click(await screen.findByRole("radio", { name: /^3D Filament Profiles/ }));
  upload();
  await waitFor(() => expect(next().disabled).toBe(false));
}

export async function toFilaments() {
  await previewFile();
  click("Next: filaments");
  await screen.findByRole("button", { name: "Next: places" });
}

export async function toPlaces() {
  await toFilaments();
  click("Next: places");
  await screen.findByRole("region", { name: "Places" });
}

export async function toCheck() {
  await toPlaces();
  click("Next: check");
  await screen.findByRole("region", { name: "What comes over" });
}
