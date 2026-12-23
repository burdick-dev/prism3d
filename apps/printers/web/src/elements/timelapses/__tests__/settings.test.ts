import { expect, test } from "bun:test";
import { waitFor, within } from "@testing-library/dom";
import type { Mode } from "../library";
import { admin, library, printers, status, vase, visit } from "./fixture";

function modes(atlas: Mode, bench: Mode) {
  return printers.map((printer) => ({ ...printer, mode: printer.id === "atlas" ? atlas : bench }));
}

test("future capture settings send only changed modes with their expectations; failure keeps the draft", async () => {
  const view = visit([], { view: "settings", ingress: "/supervisor/session" });
  const { screen } = view;
  const atlas = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Atlas" });
  expect(atlas.value).toBe("off");
  expect(screen.getByRole("link", { name: "Timelapses" }).getAttribute("href")).toBe("/supervisor/session/timelapses");
  expect(
    within(screen.getByRole("combobox", { name: "Bench" })).queryByRole("option", { name: "Import Bambu video" }),
  ).toBeNull();
  await view.select("Atlas", "bambu");
  await view.select("Bench", "off");
  await view.click("Apply to new prints");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("settings_failed");
  expect(atlas.value).toBe("bambu");
  view.route("PUT", "/settings", () => status(204));
  view.route("GET", "", () => library([], modes("bambu", "off")));
  await view.click("Apply to new prints");
  expect((await screen.findByRole("status")).getAttribute("data-result")).toBe("settings_saved");
  expect(view.sent("PUT", "/settings").at(-1)?.body).toEqual({
    printers: [
      { id: "atlas", mode: "bambu", expected: "off" },
      { id: "bench", mode: "off", expected: "layers" },
    ],
  });
  await waitFor(() => expect(atlas.disabled).toBe(false));
  await view.select("Atlas", "layers");
  expect(screen.queryByRole("status")).toBeNull();
});

test("a settings conflict discards edits and requires a new choice against the refreshed mode", async () => {
  const view = visit([], { view: "settings" });
  const { screen } = view;
  const atlas = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Atlas" });
  const apply = screen.getByRole<HTMLButtonElement>("button", { name: "Apply to new prints" });
  expect(apply.disabled).toBe(true);
  await view.select("Atlas", "bambu");
  await view.select("Atlas", "off");
  expect(apply.disabled).toBe(true);
  await view.select("Atlas", "bambu");
  const readback = Promise.withResolvers<Response>();
  view.route("PUT", "/settings", () => status(409));
  view.route("GET", "", () => readback.promise.then((response) => response.clone()));
  await view.click("Apply to new prints");
  await waitFor(() => expect(view.sent("GET")).toHaveLength(2));
  expect(atlas.disabled).toBe(true);
  readback.resolve(library([], modes("layers", "layers")));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("settings_changed");
  await waitFor(() => expect(atlas.value).toBe("layers"));
  expect(apply.disabled).toBe(true);
  view.route("PUT", "/settings", () => status(204));
  view.route("GET", "", () => library([], modes("bambu", "layers")));
  await view.select("Atlas", "bambu");
  await view.click("Apply to new prints");
  expect((await screen.findByRole("status")).getAttribute("data-result")).toBe("settings_saved");
  expect(view.sent("PUT", "/settings").map(({ body }) => body)).toEqual([
    { printers: [{ id: "atlas", mode: "bambu", expected: "off" }] },
    { printers: [{ id: "atlas", mode: "bambu", expected: "layers" }] },
  ]);
});

test("a failed conflict refresh leaves modes read-only until a verified reload", async () => {
  const view = visit([], { view: "settings" });
  const { screen } = view;
  const atlas = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Atlas" });
  await view.select("Atlas", "layers");
  view.route("PUT", "/settings", () => status(409));
  view.route("GET", "", () => status(503));
  await view.click("Apply to new prints");
  await screen.findByRole("button", { name: "Reload" });
  expect(atlas.disabled).toBe(true);
  view.route("GET", "", () => library([]));
  await view.click("Reload");
  await waitFor(() => expect(atlas.disabled).toBe(false));
  expect(atlas.value).toBe("off");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Apply to new prints" }).disabled).toBe(true);
});

test("an incoming mode change invalidates the local draft before its first save", async () => {
  const view = visit([{ ...vase, state: "capturing" }], { view: "settings" });
  const { screen } = view;
  const atlas = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Atlas" });
  await view.select("Atlas", "bambu");
  atlas.focus();
  view.route("GET", "", () => library([], modes("layers", "layers").reverse()));
  expect((await screen.findByRole("alert", {}, { timeout: 4_000 })).getAttribute("data-error")).toBe(
    "settings_changed",
  );
  const current = screen.getByRole<HTMLSelectElement>("combobox", { name: "Atlas" });
  expect(current.value).toBe("layers");
  expect(view.doc.activeElement).toBe(current);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Apply to new prints" }).disabled).toBe(true);
  expect(view.sent("PUT", "/settings")).toHaveLength(0);
});

test("leaving settings discards the draft; an obsolete write cannot mark a new session's settings saved", async () => {
  const view = visit([], { view: "settings" });
  const { screen } = view;
  await screen.findByRole("combobox", { name: "Atlas" });
  await view.select("Atlas", "bambu");
  view.element.removeAttribute("view");
  await screen.findByRole("heading", { name: "Timelapses" });
  view.element.setAttribute("view", "settings");
  expect((await screen.findByRole<HTMLSelectElement>("combobox", { name: "Atlas" })).value).toBe("off");
  const deferred = Promise.withResolvers<Response>();
  view.route("PUT", "/settings", () => deferred.promise);
  await view.select("Atlas", "bambu");
  await view.click("Apply to new prints");
  await waitFor(() => expect(view.sent("PUT", "/settings")).toHaveLength(1));
  view.runtime.setSession({ ...admin, epoch: 2 });
  await waitFor(() => expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Atlas" }).value).toBe("off"));
  deferred.resolve(status(204));
  await waitFor(() => expect(view.sent("GET")).toHaveLength(2));
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Apply to new prints" }).disabled).toBe(true);
});
