import { expect, test } from "bun:test";
import { fireEvent, screen, within } from "@testing-library/react";
import { button, calibrated, confirm, day, empty, light, nameField, path, post, preview, visit } from "./fixtures";

test("an uncalibrated printer never takes a photo until asked; add saves the outline with the inspected photo", async () => {
  const { api, click, user } = await visit(empty);
  screen.getByText(/Atlas/);
  screen.getByRole("heading", { name: "Plate check" });
  screen.getByText("Advisory only");
  expect(screen.getByRole("link", { name: "Back to Printers" }).getAttribute("href")).toBe("/");
  expect(button("Calibration").getAttribute("aria-pressed")).toBe("true");
  expect(button("Check plate").disabled).toBe(true);
  expect(button("Save area").disabled).toBe(true);
  expect(confirm().disabled).toBe(true);
  expect(api.sent("POST", path)).toEqual([]);
  api.route(post, { body: preview });
  await click("Take new photo");
  expect((await screen.findByAltText<HTMLImageElement>("New plate photo")).src).toBe(preview.image);
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "preview", revision: "first" });
  button("Corner 1").focus();
  await user.keyboard("{ArrowRight}{ArrowUp}");
  expect(button("Corner 1").getAttribute("aria-description")).toBe(
    "21% from left, 29% from top. Move with the arrow keys.",
  );
  const add = button("Add empty reference");
  await user.type(nameField(), "   ");
  await user.click(confirm());
  expect(add.disabled).toBe(true);
  await user.click(confirm());
  await user.type(nameField(), "Daylight ");
  expect(add.disabled).toBe(true);
  await user.click(confirm());
  api.route(post, { body: { ...calibrated, references: [day] } });
  await user.click(add);
  await screen.findByText("Empty reference and detection area saved.");
  expect(api.sent("POST", path).at(-1)?.body).toEqual({
    action: "add",
    revision: "first",
    token: preview.token,
    confirmed: true,
    name: "Daylight",
    area: [
      [0.2 + 0.01, 0.29],
      [0.8, 0.3],
      [0.9, 0.83],
      [0.1, 0.83],
    ],
  });
  expect(confirm().checked).toBe(false);
  expect(button("Add empty reference").disabled).toBe(true);
  expect(screen.queryByAltText("New plate photo")).toBeNull();
  await click("Check plate");
  button("Check now");
  button("View Daylight");
});

test("a retake requires another inspection; invalid geometry blocks both saves until reset", async () => {
  const { user, api, click } = await visit(empty);
  api.route(post, { body: preview });
  await click("Take new photo");
  await user.type(nameField(), "a".repeat(41));
  expect(nameField().value).toHaveLength(40);
  await user.click(confirm());
  api.route(post, { body: { token: "replacement", image: light.image } });
  await click("Take new photo");
  expect(screen.getByAltText<HTMLImageElement>("New plate photo").src).toBe(light.image);
  expect(confirm().checked).toBe(false);
  await user.type(nameField(), "Light");
  await user.click(confirm());
  button("Corner 1").focus();
  await user.keyboard("{ArrowRight>60/}");
  screen.getByRole("alert");
  expect(button("Save area").disabled).toBe(true);
  expect(button("Add empty reference").disabled).toBe(true);
  await click("Reset corners");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(button("Add empty reference").disabled).toBe(false);
  api.route(post, { body: { ...empty, revision: "saved", area: calibrated.area } });
  await click("Save area");
  await screen.findByText(/Detection area saved/);
  expect(api.sent("POST", path).at(-1)?.body).toMatchObject({ action: "area", revision: empty.revision });
  expect(button("Add empty reference").disabled).toBe(true);
  expect(confirm().checked).toBe(false);
  api.route(post, { body: preview });
  await click("Take new photo");
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "preview", revision: "saved" });
  expect(button("Corner 1").getAttribute("aria-description")).toBe(
    "25% from left, 25% from top. Move with the arrow keys.",
  );
});

test("editing from a saved reference does not re-use it as an inspected new photo", async () => {
  const { click, api, user } = await visit();
  await click("Calibration");
  expect(nameField().disabled).toBe(true);
  const corner = button("Corner 2");
  fireEvent.pointerDown(corner, { button: 0, pointerId: 4, clientX: 5, clientY: 8 });
  fireEvent.pointerMove(corner, { pointerId: 4, clientX: 5, clientY: 8 });
  fireEvent.pointerCancel(corner, { pointerId: 4 });
  corner.focus();
  await user.keyboard("{ArrowLeft}");
  const area = [
    [0.25, 0.25],
    [0.74, 0.25],
    [0.9, 0.9],
    [0.1, 0.9],
  ];
  api.route(post, { body: { ...calibrated, revision: "third", area } });
  await click("Save area");
  await screen.findByText(/Detection area saved/);
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "area", revision: "second", area });
  await click("Reset corners");
  expect(screen.queryByText(/Detection area saved/)).toBeNull();
  await click("Check plate");
  await click("Calibration");
  expect(button("Corner 2").getAttribute("aria-description")).toBe(
    "74% from left, 25% from top. Move with the arrow keys.",
  );
});

test("a full library can be inspected; removing a specific reference requires confirmation", async () => {
  const references = [day, light, ...["Dusk", "Noon", "Night"].map((name) => ({ ...day, name, id: name }))];
  const { click, api } = await visit({ ...calibrated, references });
  await click("View Enclosure light");
  const dialog = within(screen.getByRole("dialog", { name: light.name }));
  expect(dialog.getByRole<HTMLImageElement>("img").src).toBe(light.image);
  await click("Close");
  expect(screen.queryByRole("dialog")).toBeNull();
  await click("Calibration");
  screen.getByText("Empty references (5/5)");
  screen.getByText(/Remove a reference before/);
  expect(screen.queryByText("Add empty reference")).toBeNull();
  await click("Remove Daylight");
  screen.getByRole("alertdialog", { name: "Remove Daylight?" });
  await click("Cancel");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(api.sent("POST", path)).toEqual([]);
  await click("Remove Enclosure light");
  api.route(post, { body: { ...calibrated, references: references.filter((ref) => ref !== light), revision: "new" } });
  await click("Confirm removal");
  await screen.findByText("Empty references (4/5)");
  expect(screen.queryByText(light.name)).toBeNull();
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "remove", revision: "second", id: light.id });
  button("Add empty reference");
});
