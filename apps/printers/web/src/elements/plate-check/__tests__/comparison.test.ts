import { expect, spyOn, test } from "bun:test";
import { waitFor, within } from "@testing-library/dom";
import { calibrated, empty, light, mount, path, post, preview, result, status, visit } from "./fixture";

test("an explicit check displays the server’s closest reference and change mask, not a clearance", async () => {
  const plate = await visit();
  expect(plate.button("Check plate").getAttribute("aria-pressed")).toBe("true");
  expect(plate.sent(post)).toEqual([]);
  plate.reply(post, result);
  await plate.click("Check now");
  const outcome = await plate.ui.findByRole("region", { name: "Comparison result" });
  within(outcome).getByRole("heading", { name: "Possible obstruction" });
  expect(plate.sent(post)).toEqual([{ action: "check", revision: "second" }]);
  expect(plate.button("Changes").getAttribute("aria-pressed")).toBe("true");
  expect(plate.ui.getByRole("img", { name: "Changed areas" }).querySelector("path")?.getAttribute("d")).toBe(
    "M42 26h1v1h-1zM43 26h1v1h-1zM43 27h1v1h-1z",
  );
  expect(
    within(outcome)
      .getAllByRole("definition")
      .map((value) => value.textContent?.trim()),
  ).toEqual(["17.1%", light.name]);

  await plate.click("Reference");
  expect(plate.ui.getByRole<HTMLImageElement>("img", { name: "Empty reference: Enclosure light" }).src).toBe(
    light.image,
  );
  expect(plate.ui.queryByRole("img", { name: "Changed areas" })).toBeNull();
  await plate.click("Current");
  expect(plate.ui.getByRole<HTMLImageElement>("img", { name: "Current plate photo" }).src).toBe(result.image);
  expect(plate.ui.queryByRole("img", { name: "Changed areas" })).toBeNull();
  await plate.click("Changes");
  plate.ui.getByRole("img", { name: "Changed areas" });

  plate.reply(post, { ...result, ratio: 0, verdict: "match", marks: [] });
  await plate.click("Check again");
  await plate.ui.findByRole("heading", { name: "No obvious change" });
  expect(plate.button("Current").getAttribute("aria-pressed")).toBe("true");
  expect(plate.ui.getAllByRole("definition")[0]?.textContent?.trim()).toBe("0.0%");
  expect(plate.ui.queryByRole("img", { name: "Changed areas" })).toBeNull();
  await plate.click("Calibration");
  await plate.click("Check plate");
  expect(plate.ui.queryByRole("region", { name: "Comparison result" })).toBeNull();
  expect(plate.ui.queryByRole("img", { name: "Current plate photo" })).toBeNull();
  expect(plate.button("Check now").disabled).toBe(false);
  expect(plate.ui.queryByRole("button", { name: /clear plate|plate cleared|start|pause/i })).toBeNull();
});

for (const verdict of ["lighting", "alignment", "proportions"]) {
  test(`incomparable ${verdict} is not treated as an empty plate`, async () => {
    const plate = await visit();
    plate.reply(post, { ...result, verdict, ratio: null, reference_id: null, marks: [] });
    await plate.click("Check now");
    await plate.ui.findByRole("heading", { name: "Unable to compare" });
    expect(plate.ui.getByRole("region", { name: "Comparison result" }).getAttribute("data-verdict")).toBe(verdict);
    expect(plate.button("Current").getAttribute("aria-pressed")).toBe("true");
    expect(plate.button("Reference").disabled).toBe(true);
    expect(plate.button("Changes").disabled).toBe(true);
    expect(plate.ui.queryByRole("definition")).toBeNull();
  });
}

test("another check drops the old photo while waiting; camera failure leaves guidance and a retry", async () => {
  const plate = await visit();
  plate.reply(post, result);
  await plate.click("Check now");
  await plate.ui.findByRole("heading", { name: "Possible obstruction" });
  await plate.click("Reference");
  const pending = Promise.withResolvers<Response>();
  plate.route(post, () => pending.promise);
  await plate.click("Check again");
  await plate.actionStatus("working");
  expect(plate.ui.queryByRole("region", { name: "Comparison result" })).toBeNull();
  expect(plate.ui.queryByRole("img", { name: "Empty reference: Enclosure light" })).toBeNull();
  expect(plate.button("Calibration").disabled).toBe(true);
  pending.resolve(status(502));
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("no_image");
  plate.ui.getByRole("heading", { name: "Unable to compare" });
  plate.reply(post, result);
  await plate.click("Check now");
  await plate.ui.findByRole("heading", { name: "Possible obstruction" });
  expect(plate.ui.queryByRole("alert")).toBeNull();
});

test("an expired photo can be retaken after a reload even when the revision has not changed", async () => {
  const plate = await visit(empty);
  await conflict(plate);
  await plate.click("Reload");
  await plate.ui.findByRole("button", { name: "Take new photo" });
  expect(plate.ui.queryByRole("img", { name: "New plate photo" })).toBeNull();
  expect(plate.confirm().checked).toBe(false);
  expect(plate.button("Add empty reference").disabled).toBe(true);
});

async function conflict(plate: Awaited<ReturnType<typeof visit>>) {
  plate.reply(post, preview);
  await plate.click("Take new photo");
  await plate.ui.findByRole("img", { name: "New plate photo" });
  await plate.setName("Empty");
  await plate.inspect();
  plate.route(post, () => status(409));
  await plate.click("Add empty reference");
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("stale");
}

test("a conflict blocks stale edits through a failed reload, then requires a new inspection", async () => {
  const plate = await visit(empty);
  await conflict(plate);
  expect(plate.ui.queryByRole("img", { name: "New plate photo" })).toBeNull();
  expect(plate.ui.queryByRole("checkbox")).toBeNull();
  plate.route(`GET ${path}`, () => status(500));
  await plate.click("Reload");
  await waitFor(() => expect(plate.ui.getByRole("alert").getAttribute("data-error")).toBe("unavailable"));
  expect(plate.ui.queryByRole("button", { name: "Save area" })).toBeNull();
  plate.reply(`GET ${path}`, { ...empty, revision: "new" });
  await plate.click("Reload");
  await plate.ui.findByRole("button", { name: "Take new photo" });
  plate.reply(post, preview);
  await plate.click("Take new photo");
  await plate.ui.findByRole("img", { name: "New plate photo" });
  expect(plate.sent(post).at(-1)).toEqual({ action: "preview", revision: "new" });
  expect(plate.confirm().checked).toBe(false);
  expect(plate.nameField().value).toBe("");
});

test("a failed save clears inspection and a printer switch cannot show another printer’s result", async () => {
  const plate = await visit();
  await plate.click("Calibration");
  plate.reply(post, preview);
  await plate.click("Take new photo");
  await plate.ui.findByRole("img", { name: "New plate photo" });
  await plate.inspect();
  plate.route(post, () => status(422));
  await plate.click("Save area");
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("invalid");
  expect(plate.confirm().checked).toBe(false);
  expect(plate.ui.queryByRole("img", { name: "New plate photo" })).toBeNull();
  await plate.click("Check plate");
  expect(plate.ui.queryByRole("alert")).toBeNull();
  plate.reply(post, result);
  await plate.click("Check now");
  await plate.ui.findByRole("heading", { name: "Possible obstruction" });
  plate.reply("GET /api/printers/other%2F1/plate-check", { ...calibrated, references: [light], name: "Other" });
  plate.check.setAttribute("printer-id", "other/1");
  await plate.ui.findByRole("heading", { name: "Empty references (1/5)" });
  expect(plate.ui.queryByRole("region", { name: "Comparison result" })).toBeNull();
  expect(plate.ui.queryByRole("img", { name: "Changed areas" })).toBeNull();
});

test("missing printer and network failure keep the back link; an expired session returns to login", async () => {
  const plate = mount();
  using assign = spyOn(plate.view.location, "assign").mockImplementation(() => {});
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("not_found");
  plate.ui.getByRole("link", { name: "Back to Printers" });
  plate.route(`GET ${path}`, () => {
    throw new Error("offline");
  });
  await plate.click("Reload");
  await waitFor(() => expect(plate.ui.getByRole("alert").getAttribute("data-error")).toBe("unreachable"));
  plate.route(`GET ${path}`, () => status(401));
  await plate.click("Reload");
  await waitFor(() => expect(plate.ui.getByRole("alert").getAttribute("data-error")).toBe("signed_out"));
  expect(assign).toHaveBeenCalledWith(
    `/login?next=${encodeURIComponent(plate.view.location.pathname + plate.view.location.search)}`,
  );
});
