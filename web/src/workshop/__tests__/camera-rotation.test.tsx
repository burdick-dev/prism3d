import { expect, test } from "bun:test";
import { screen } from "../../__tests__/as-admin";
import { nth } from "../../__tests__/items";
import { add, button, edit } from "./camera-form";
import { coreOneModel, u1Model, x1cModel } from "./fixtures";

const rotation = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Camera rotation" });

test("an added printer can use a quarter turn before discovery", async () => {
  const { api, user } = await add(u1Model);
  expect(rotation().value).toBe("");
  await user.selectOptions(rotation(), "270");
  await user.click(button("Connect"));
  await screen.findByRole("heading", { name: "Printers" });
  expect(nth(api.sent("POST", "/api/printers"), 0).body).toMatchObject({ camera_rotation: 270 });
});

test("an explicit zero replaces Moonraker rotation, without changing the source", async () => {
  const { user, save } = await edit({
    camera: {
      kind: "mjpeg",
      shown: "Chamber",
      orientation: { rotation: 90, flip_horizontal: true, flip_vertical: false, aspect_ratio: "4:3", revision: "a" },
    },
    camera_choices: { source: "automatic", automatic: "front", cameras: [] },
  });
  await user.selectOptions(rotation(), "0");
  const body = await save();
  expect(body).toMatchObject({ camera_rotation: 0 });
  expect(body).not.toHaveProperty("camera_source");
});

test("resetting a Bambu rotation sends null without changing the printer connection", async () => {
  const { user, save } = await edit({ model: x1cModel, serial: "test", has_token: true, camera_rotation: 180 });
  expect(rotation().value).toBe("180");
  await user.selectOptions(rotation(), "");
  const body = await save();
  expect(body).toMatchObject({ camera_rotation: null });
  expect(body).not.toHaveProperty("bambu_controls");
});

test("unchanged PrusaLink camera rotation is not reasserted on unrelated saves", async () => {
  const { user, save } = await edit({ model: coreOneModel, camera_rotation: 0 });
  expect(rotation().value).toBe("0");
  await user.selectOptions(rotation(), "90");
  await user.selectOptions(rotation(), "0");
  expect(await save()).not.toHaveProperty("camera_rotation");
});
