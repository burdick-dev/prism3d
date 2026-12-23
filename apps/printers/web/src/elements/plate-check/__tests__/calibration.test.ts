import { expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import type { Area } from "../model";
import { calibrated, day, empty, light, post, preview, visit } from "./fixture";

test("an uncalibrated printer takes no photo on entry; add saves the outline with the inspected photo", async () => {
  const plate = await visit(empty);
  plate.ui.getByRole("heading", { name: "Plate check" });
  expect(plate.ui.getByRole("link", { name: "Back to Printers" }).getAttribute("href")).toBe("/");
  expect(plate.button("Calibration").getAttribute("aria-pressed")).toBe("true");
  expect(plate.button("Check plate").disabled).toBe(true);
  expect(plate.button("Save area").disabled).toBe(true);
  expect(plate.confirm().disabled).toBe(true);
  expect(plate.sent(post)).toEqual([]);

  plate.reply(post, preview);
  await plate.click("Take new photo");
  expect((await plate.ui.findByRole<HTMLImageElement>("img", { name: "New plate photo" })).src).toBe(preview.image);
  expect(plate.sent(post).at(-1)).toEqual({ action: "preview", revision: "first" });
  await plate.arrow(1, "ArrowRight");
  await plate.arrow(1, "ArrowUp");
  const corner = plate.button("Corner 1");
  expect(
    plate.ui.getByRole("button", {
      name: "Corner 1",
      description: "21% from left, 29% from top. Move with the arrow keys.",
    }),
  ).toBe(corner);
  expect(plate.doc.activeElement).toBe(corner);

  await plate.setName("   ");
  await plate.inspect();
  expect(plate.button("Add empty reference").disabled).toBe(true);
  await plate.inspect();
  await plate.setName("Daylight ");
  expect(plate.button("Add empty reference").disabled).toBe(true);
  await plate.inspect();
  plate.save({ ...calibrated, references: [day] });
  await plate.click("Add empty reference");
  await plate.actionStatus("add");
  expect(plate.sent(post).at(-1)).toEqual({
    action: "add",
    revision: "first",
    token: preview.token,
    confirmed: true,
    name: "Daylight",
    area: [
      [0.21000000000000002, 0.29],
      [0.8, 0.3],
      [0.9, 0.83],
      [0.1, 0.83],
    ],
  });
  expect(plate.confirm().checked).toBe(false);
  expect(plate.button("Add empty reference").disabled).toBe(true);
  expect(plate.ui.queryByRole("img", { name: "New plate photo" })).toBeNull();
  await plate.click("Check plate");
  plate.button("Check now");
  plate.button("View Daylight");
});

test("a retake requires another inspection; invalid geometry blocks both saves until reset", async () => {
  const plate = await visit(empty);
  plate.reply(post, preview);
  await plate.click("Take new photo");
  await plate.ui.findByRole("img", { name: "New plate photo" });
  expect(plate.nameField().maxLength).toBe(40);
  await plate.setName("Bright");
  await plate.inspect();
  plate.reply(post, { token: "replacement", image: light.image });
  await plate.click("Take new photo");
  expect((await plate.ui.findByRole<HTMLImageElement>("img", { name: "New plate photo" })).src).toBe(light.image);
  expect(plate.confirm().checked).toBe(false);
  expect(plate.nameField().value).toBe("");

  await plate.setName("Light");
  await plate.inspect();
  await plate.arrow(1, "ArrowRight", 60);
  expect(plate.ui.getByRole("alert").getAttribute("data-error")).toBe("invalid_area");
  expect(plate.button("Save area").disabled).toBe(true);
  expect(plate.button("Add empty reference").disabled).toBe(true);
  await plate.click("Reset corners");
  expect(plate.ui.queryByRole("alert")).toBeNull();
  expect(plate.button("Add empty reference").disabled).toBe(false);

  plate.save({ ...empty, revision: "saved", area: calibrated.area });
  await plate.click("Save area");
  await plate.actionStatus("area");
  expect(plate.sent(post).at(-1)).toMatchObject({ action: "area", revision: empty.revision });
  expect(plate.button("Add empty reference").disabled).toBe(true);
  expect(plate.confirm().checked).toBe(false);
  plate.reply(post, preview);
  await plate.click("Take new photo");
  await plate.ui.findByRole("img", { name: "New plate photo" });
  expect(plate.sent(post).at(-1)).toEqual({ action: "preview", revision: "saved" });
  plate.ui.getByRole("button", {
    name: "Corner 1",
    description: "25% from left, 25% from top. Move with the arrow keys.",
  });
});

test("editing from a saved reference does not re-use it as an inspected new photo", async () => {
  const plate = await visit();
  await plate.click("Calibration");
  expect(plate.nameField().disabled).toBe(true);
  const corner = plate.button("Corner 2");
  fireEvent.pointerDown(corner, { button: 0, pointerId: 4, clientX: 5, clientY: 8 });
  fireEvent.pointerMove(corner, { pointerId: 4, clientX: 5, clientY: 8 });
  fireEvent.pointerCancel(corner, { pointerId: 4 });
  await plate.arrow(2, "ArrowLeft");
  const area: Area = [
    [0.25, 0.25],
    [0.74, 0.25],
    [0.9, 0.9],
    [0.1, 0.9],
  ];
  plate.save({ ...calibrated, revision: "third", area });
  await plate.click("Save area");
  await plate.actionStatus("area");
  expect(plate.sent(post).at(-1)).toEqual({ action: "area", revision: "second", area });
  await plate.click("Reset corners");
  expect(plate.ui.queryByRole("status")).toBeNull();
  await plate.click("Check plate");
  await plate.click("Calibration");
  plate.ui.getByRole("button", {
    name: "Corner 2",
    description: "74% from left, 25% from top. Move with the arrow keys.",
  });
});

test("a full library can be inspected; removing a specific reference requires confirmation and restores focus", async () => {
  const references = [day, light, ...["Dusk", "Noon", "Night"].map((name) => ({ ...day, name, id: name }))];
  const plate = await visit({ ...calibrated, references });
  const opener = plate.button("View Enclosure light");
  await plate.click("View Enclosure light");
  const dialog = within(plate.ui.getByRole("dialog", { name: light.name }));
  expect(dialog.getByRole<HTMLImageElement>("img").src).toBe(light.image);
  expect(plate.doc.activeElement).toBe(dialog.getByRole("button", { name: "Close" }));
  await plate.click("Close");
  expect(plate.ui.queryByRole("dialog")).toBeNull();
  expect(plate.doc.activeElement).toBe(opener);

  await plate.click("Calibration");
  plate.ui.getByRole("heading", { name: "Empty references (5/5)" });
  expect(plate.ui.queryByRole("button", { name: "Add empty reference" })).toBeNull();
  const cancelOpener = plate.button("Remove Daylight");
  await plate.click("Remove Daylight");
  plate.ui.getByRole("alertdialog", { name: "Remove Daylight?" });
  expect(plate.doc.activeElement).toBe(plate.button("Cancel"));
  await plate.click("Cancel");
  expect(plate.ui.queryByRole("alertdialog")).toBeNull();
  expect(plate.doc.activeElement).toBe(cancelOpener);
  expect(plate.sent(post)).toEqual([]);
  await plate.click("Remove Enclosure light");
  plate.save({ ...calibrated, references: references.filter((ref) => ref !== light), revision: "new" });
  await plate.click("Confirm removal");
  expect(plate.doc.activeElement).toBe(await plate.ui.findByRole("heading", { name: "Empty references (4/5)" }));
  expect(plate.ui.queryByRole("button", { name: "View Enclosure light" })).toBeNull();
  expect(plate.sent(post).at(-1)).toEqual({ action: "remove", revision: "second", id: light.id });
  plate.button("Add empty reference");
});
