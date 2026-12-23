import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { Calibration } from "../model";
import { calibrated, day, empty, path, post, preview, status, visit } from "./fixture";

const label = "Check plate automatically before printing";
type Plate = Awaited<ReturnType<typeof visit>>;
const automatic = ({ ui }: Plate) => ui.getByRole<HTMLInputElement>("checkbox", { name: label });

async function toggle(plate: Plate) {
  if (!automatic(plate).disabled) fireEvent.click(automatic(plate));
  await plate.check.updateComplete;
}

function describedBy(plate: Plate) {
  const id = automatic(plate).getAttribute("aria-describedby");
  const help = id && plate.doc.getElementById(id);
  if (!help) throw new Error("The automatic choice must have a programmatic description");
  return help;
}

test("automatic checks are absent for unsupported printers and outside Calibration", async () => {
  const unsupported = await visit();
  await unsupported.click("Calibration");
  expect(unsupported.ui.queryByRole("checkbox", { name: label })).toBeNull();
  const supported = await visit({ ...calibrated, trigger: "review" });
  expect(supported.ui.queryByRole("checkbox", { name: label })).toBeNull();
  await supported.click("Calibration");
  expect(automatic(supported).disabled).toBe(false);
});

test.each<Pick<Calibration, "area" | "references">>([
  { area: null, references: calibrated.references },
  { area: calibrated.area, references: [] },
])("enabling needs both a saved area and a reference: %j", async (missing) => {
  const plate = await visit({ ...calibrated, ...missing, trigger: "review" });
  expect(automatic(plate).checked).toBe(false);
  expect(automatic(plate).disabled).toBe(true);
  expect(describedBy(plate).getAttribute("data-trigger")).toBe("review");
  expect(describedBy(plate).children).toHaveLength(3);
  await toggle(plate);
  expect(plate.sent(post)).toEqual([]);
});

test("the separate opt-in saves in either direction and uses the updated revision", async () => {
  const body: Calibration = { ...calibrated, trigger: "preparation" };
  const plate = await visit(body);
  await plate.click("Calibration");
  expect(automatic(plate).checked).toBe(false);
  expect(describedBy(plate).getAttribute("data-trigger")).toBe("preparation");
  expect(describedBy(plate).children).toHaveLength(2);

  const pending = Promise.withResolvers<Response>();
  plate.route(post, () => pending.promise);
  await toggle(plate);
  await plate.actionStatus("working");
  expect(automatic(plate).checked).toBe(false);
  expect(automatic(plate).disabled).toBe(true);
  expect(plate.button("Take new photo").disabled).toBe(true);
  expect(plate.sent(post).at(-1)).toEqual({ action: "automatic", enabled: true, revision: "second" });

  const enabled: Calibration = { ...body, revision: "enabled", pre_print_enabled: true };
  plate.reply(`GET ${path}`, enabled);
  pending.resolve(Response.json(enabled));
  await plate.actionStatus("automatic");
  expect(automatic(plate).checked).toBe(true);

  plate.save({ ...body, revision: "disabled" });
  await toggle(plate);
  await plate.actionStatus("automatic");
  expect(automatic(plate).checked).toBe(false);
  expect(plate.sent(post).at(-1)).toEqual({ action: "automatic", enabled: false, revision: "enabled" });
});

test("neither a changed outline nor a photo being inspected is discarded by the opt-in", async () => {
  const plate = await visit({ ...calibrated, trigger: "review" });
  await plate.click("Calibration");
  await plate.arrow(1, "ArrowRight");
  expect(automatic(plate).disabled).toBe(true);
  await toggle(plate);
  plate.ui.getByRole("button", {
    name: "Corner 1",
    description: "26% from left, 25% from top. Move with the arrow keys.",
  });
  expect(plate.sent(post)).toEqual([]);
  await plate.arrow(1, "ArrowLeft");
  expect(automatic(plate).disabled).toBe(false);

  plate.reply(post, preview);
  await plate.click("Take new photo");
  await plate.ui.findByRole("img", { name: "New plate photo" });
  await plate.setName("Cloudy");
  await plate.inspect();
  expect(automatic(plate).disabled).toBe(true);
  await toggle(plate);
  expect(plate.nameField().value).toBe("Cloudy");
  expect(plate.confirm().checked).toBe(true);
  expect(plate.button("Add empty reference").disabled).toBe(false);
  await plate.click("Check plate");
  await plate.click("Calibration");
  expect(automatic(plate).disabled).toBe(false);
});

test("a rejected setting keeps the saved choice; a conflict reloads the server’s current calibration", async () => {
  const body: Calibration = { ...calibrated, references: [day], trigger: "review", pre_print_enabled: true };
  const plate = await visit(body);
  await plate.click("Calibration");
  plate.route(post, () => status(422));
  await toggle(plate);
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("automatic_invalid");
  expect(automatic(plate).checked).toBe(true);
  expect(automatic(plate).disabled).toBe(false);

  plate.route(post, () => status(409));
  await toggle(plate);
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("automatic_stale");
  expect(plate.ui.queryByRole("checkbox", { name: label })).toBeNull();
  plate.reply(`GET ${path}`, { ...empty, trigger: "review" });
  await plate.click("Reload");
  await plate.ui.findByRole("checkbox", { name: label });
  expect(automatic(plate).checked).toBe(false);
  expect(automatic(plate).disabled).toBe(true);
});

test("removing the last reference reflects the automatic setting cleared by the server", async () => {
  const plate = await visit({ ...calibrated, references: [day], trigger: "preparation", pre_print_enabled: true });
  await plate.click("Calibration");
  expect(automatic(plate).checked).toBe(true);
  await plate.click("Remove Daylight");
  plate.save({ ...empty, revision: "removed", trigger: "preparation" });
  await plate.click("Confirm removal");
  await plate.actionStatus("remove");
  expect(automatic(plate).checked).toBe(false);
  expect(automatic(plate).disabled).toBe(true);
  expect(plate.button("Check plate").disabled).toBe(true);
});

test("multiple placements give each automatic choice and corner its own accessible relationships", async () => {
  const plate = await visit({ ...calibrated, trigger: "review" });
  const other = plate.doc.createElement("printers-plate-check");
  other.setAttribute("printer-id", "atlas");
  plate.doc.body.append(other);
  await plate.click("Calibration");
  const sibling = within(other);
  fireEvent.click(await sibling.findByRole("button", { name: "Calibration" }));
  await waitFor(() => {
    expect(sibling.getByRole("checkbox", { name: label }).getAttribute("aria-describedby")).not.toBe(
      automatic(plate).getAttribute("aria-describedby"),
    );
    expect(sibling.getByRole("button", { name: "Corner 1" }).getAttribute("aria-describedby")).not.toBe(
      plate.button("Corner 1").getAttribute("aria-describedby"),
    );
  });
});
