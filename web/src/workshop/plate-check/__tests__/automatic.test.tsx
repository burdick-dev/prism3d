import { expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { Calibration } from "../data";
import { button, calibrated, confirm, day, empty, nameField, path, post, preview, visit } from "./fixtures";

const label = "Check plate automatically before printing";
const automatic = () => screen.getByRole<HTMLInputElement>("checkbox", { name: label });
const setting = /Automatic plate check setting saved/;

test("automatic checks are absent for unsupported printers and outside Calibration", async () => {
  const { click } = await visit({ ...calibrated, trigger: null });
  await click("Calibration");
  expect(screen.queryByRole("checkbox", { name: label })).toBeNull();
  await click("Check plate");
  button("Check now");
});

test.each<Pick<Calibration, "area" | "references">>([
  { area: null, references: calibrated.references },
  { area: calibrated.area, references: [] },
])("enabling needs both a saved area and a reference: %j", async (missing) => {
  const { api, user } = await visit({ ...calibrated, ...missing, trigger: "review" });
  expect(automatic().checked).toBe(false);
  expect(automatic().disabled).toBe(true);
  screen.getByText(/Save a detection area and add an empty reference/);
  screen.getByText(/only when Production reviews a staged job.*does not run for slicer starts/);
  await user.click(automatic());
  expect(api.sent("POST", path)).toEqual([]);
});

test("the separate opt-in saves in either direction and uses the updated revision", async () => {
  const body = { ...calibrated, trigger: "preparation" } as const;
  const { click, api, user } = await visit(body);
  expect(screen.queryByRole("checkbox", { name: label })).toBeNull();
  await click("Calibration");
  expect(automatic().checked).toBe(false);
  screen.getByText(/after the printer has started.*preparation before layer one/);
  screen.getByText(/does not pause or authorize printing or replace in-person inspection/);

  const pending = Promise.withResolvers<{ body: typeof body & { pre_print_enabled: boolean } }>();
  api.route(post, () => pending.promise);
  await user.click(automatic());
  await screen.findByText("Working…");
  expect(automatic().checked).toBe(false);
  expect(automatic().disabled).toBe(true);
  expect(button("Take new photo").disabled).toBe(true);
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "automatic", enabled: true, revision: "second" });
  pending.resolve({ body: { ...body, revision: "enabled", pre_print_enabled: true } });
  await screen.findByText(setting);
  expect(automatic().checked).toBe(true);

  api.route(post, { body });
  await user.click(automatic());
  await screen.findByText(setting);
  expect(automatic().checked).toBe(false);
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "automatic", enabled: false, revision: "enabled" });
});

test("neither a changed outline nor a photo being inspected is discarded by the opt-in", async () => {
  const body = { ...calibrated, trigger: "review" } as const;
  const { api, click, user } = await visit(body);
  await click("Calibration");
  button("Corner 1").focus();
  await user.keyboard("{ArrowRight}");
  expect(automatic().disabled).toBe(true);
  screen.getByText(/Save or discard the calibration draft/);
  await user.click(automatic());
  expect(button("Corner 1").getAttribute("aria-description")).toBe(
    "26% from left, 25% from top. Move with the arrow keys.",
  );
  expect(api.sent("POST", path)).toEqual([]);
  button("Corner 1").focus();
  await user.keyboard("{ArrowLeft}");
  expect(automatic().disabled).toBe(false);

  api.route(post, { body: preview });
  await click("Take new photo");
  await screen.findByAltText("New plate photo");
  await user.type(nameField(), "Cloudy");
  await user.click(confirm());
  expect(automatic().disabled).toBe(true);
  await user.click(automatic());
  expect(nameField().value).toBe("Cloudy");
  expect(confirm().checked).toBe(true);
  expect(button("Add empty reference").disabled).toBe(false);
  await click("Check plate");
  await click("Calibration");
  expect(automatic().disabled).toBe(false);
});

test("a rejected setting keeps the saved choice; a conflict reloads the server’s current calibration", async () => {
  const body: Calibration = { ...calibrated, references: [day], trigger: "review", pre_print_enabled: true };
  const { api, click, user } = await visit(body);
  await click("Calibration");
  api.route(post, { status: 422 });
  await user.click(automatic());
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("automatic_invalid");
  expect(automatic().checked).toBe(true);
  expect(automatic().disabled).toBe(false);

  api.route(post, { status: 409 });
  await user.click(automatic());
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("automatic_stale");
  expect(screen.queryByRole("checkbox", { name: label })).toBeNull();
  api.route(`GET ${path}`, { body: { ...empty, trigger: "review" } });
  await click("Reload");
  await screen.findByRole("checkbox", { name: label });
  expect(automatic().checked).toBe(false);
  expect(automatic().disabled).toBe(true);
});

test("removing the last reference reflects the automatic setting cleared by the server", async () => {
  const { api, click } = await visit({
    ...calibrated,
    references: [day],
    trigger: "preparation",
    pre_print_enabled: true,
  });
  await click("Calibration");
  expect(automatic().checked).toBe(true);
  await click("Remove Daylight");
  api.route(post, { body: { ...empty, revision: "removed", trigger: "preparation" } });
  await click("Confirm removal");
  await screen.findByText("Empty reference removed.");
  expect(automatic().checked).toBe(false);
  expect(automatic().disabled).toBe(true);
  expect(button("Check plate").disabled).toBe(true);
});
