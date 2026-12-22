import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { PlateCheck } from "../plate-check";
import { button, calibrated, confirm, empty, light, nameField, path, post, preview, result, visit } from "./fixtures";

test("an explicit check displays the server’s closest reference, change mask and advisory, not a clearance", async () => {
  const { click, api } = await visit();
  expect(button("Check plate").getAttribute("aria-pressed")).toBe("true");
  screen.getByText(/No machine actions/);
  expect(api.sent("POST", path)).toEqual([]);
  api.route(post, { body: result });
  await click("Check now");
  await screen.findByRole("heading", { name: "Possible obstruction" });
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "check", revision: "second" });
  expect(button("Changes").getAttribute("aria-pressed")).toBe("true");
  screen.getByRole("img", { name: "Changed areas" });
  screen.getByText("17.1%");
  screen.getByText("Closest reference");
  await click("Reference");
  expect(screen.getByAltText<HTMLImageElement>("Empty reference: Enclosure light").src).toBe(light.image);
  expect(screen.queryByRole("img", { name: "Changed areas" })).toBeNull();
  await click("Current");
  expect(screen.getByAltText<HTMLImageElement>("Current plate photo").src).toBe(result.image);
  expect(screen.queryByRole("img", { name: "Changed areas" })).toBeNull();
  await click("Changes");
  screen.getByRole("img", { name: "Changed areas" });
  api.route(post, { body: { ...result, ratio: 0, verdict: "match", marks: [] } });
  await click("Check again");
  await screen.findByRole("heading", { name: "No obvious change" });
  expect(button("Current").getAttribute("aria-pressed")).toBe("true");
  screen.getByText("0.0%");
  screen.getByText(/Small or low-contrast objects may be missed/);
  screen.getByText(/inspect it in person/);
  expect(screen.queryByRole("img", { name: "Changed areas" })).toBeNull();
  expect(screen.queryByText("Possible obstruction")).toBeNull();
  await click("Calibration");
  await click("Check plate");
  expect(screen.queryByText("No obvious change")).toBeNull();
  expect(screen.queryByAltText("Current plate photo")).toBeNull();
  button("Check now");
});

for (const [verdict, guidance] of [
  ["lighting", /lighting is too different/],
  ["alignment", /Large changes may mean an obstruction or a shifted camera/],
  ["proportions", /proportions changed/],
] as const) {
  test(`incomparable ${verdict} is not treated as an empty plate`, async () => {
    const { click, api } = await visit();
    api.route(post, { body: { ...result, verdict, ratio: null, reference_id: null, marks: [] } });
    await click("Check now");
    await screen.findByRole("heading", { name: "Unable to compare" });
    screen.getByText(guidance);
    expect(button("Current").getAttribute("aria-pressed")).toBe("true");
    expect(button("Reference").disabled).toBe(true);
    expect(button("Changes").disabled).toBe(true);
    expect(screen.queryByText("Visible area changed")).toBeNull();
  });
}

test("another check drops the old photo while waiting; a camera failure leaves only guidance and a retry", async () => {
  const { click, api } = await visit();
  api.route(post, { body: result });
  await click("Check now");
  await click("Reference");
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(post, () => pending.promise);
  await click("Check again");
  screen.getByText(/Checking plate/);
  expect(screen.queryByText("Possible obstruction")).toBeNull();
  expect(screen.queryByAltText("Empty reference: Enclosure light")).toBeNull();
  expect(button("Calibration").disabled).toBe(true);
  pending.resolve({ status: 502 });
  expect((await screen.findByRole("alert")).textContent).toContain("No fresh image");
  screen.getByText(/Discovery-only and personal cameras cannot be used/);
  screen.getByText("Unable to compare");
  api.route(post, { body: result });
  await click("Check now");
  await screen.findByText("Possible obstruction");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("an expired photo can be retaken after a reload even when the revision has not changed", async () => {
  const { api, click, user } = await visit(empty);
  api.route(post, { body: preview });
  await click("Take new photo");
  await user.type(nameField(), "Expired");
  await user.click(confirm());
  api.route(post, { status: 409 });
  await click("Add empty reference");
  await click("Reload");
  await screen.findByText("Take new photo");
  expect(screen.queryByAltText("New plate photo")).toBeNull();
  expect(confirm().checked).toBe(false);
  expect(button("Add empty reference").disabled).toBe(true);
});

test("a conflict blocks stale previews and edits until a successful load and a new inspection", async () => {
  const { api, user, click } = await visit(empty);
  api.route(post, { body: preview });
  await click("Take new photo");
  await user.type(nameField(), "Plate");
  await user.click(confirm());
  api.route(post, { status: 409 });
  await click("Add empty reference");
  expect((await screen.findByRole("alert")).textContent).toContain("Reload and take a new photo");
  expect(screen.queryByAltText("New plate photo")).toBeNull();
  expect(screen.queryByRole("checkbox")).toBeNull();
  api.route(`GET ${path}`, { status: 500 });
  await click("Reload");
  await screen.findByText(/unavailable/);
  expect(screen.queryByText("Save area")).toBeNull();
  api.route(`GET ${path}`, { body: { ...empty, revision: "new" } });
  await click("Reload");
  await screen.findByText("Take new photo");
  api.route(post, { body: preview });
  await click("Take new photo");
  expect(api.sent("POST", path).at(-1)?.body).toEqual({ action: "preview", revision: "new" });
  expect(confirm().checked).toBe(false);
  expect(nameField().value).toBe("");
});

test("a failed save clears the inspection and a printer switch cannot show another printer’s result", async () => {
  const { api, click, user, view } = await visit();
  await click("Calibration");
  api.route(post, { body: preview });
  await click("Take new photo");
  await user.click(confirm());
  api.route(post, { status: 422 });
  await click("Save area");
  expect((await screen.findByRole("alert")).textContent).toContain("Check the detection area");
  expect(confirm().checked).toBe(false);
  expect(screen.queryByAltText("New plate photo")).toBeNull();
  await click("Check plate");
  expect(screen.queryByRole("alert")).toBeNull();
  api.route(post, { body: result });
  await click("Check now");
  await screen.findByText("Possible obstruction");
  api.route("GET /api/printers/other%2F1/plate-check", { body: { ...calibrated, name: "Other" } });
  view.rerender(<PlateCheck printerId="other/1" />);
  await screen.findByText(/Other/);
  expect(screen.queryByText("Possible obstruction")).toBeNull();
  expect(screen.queryByRole("img", { name: "Changed areas" })).toBeNull();
});

test("missing printer and network failure keep the back link available; an expired session returns to login", async () => {
  const api = fakeApi();
  render(<PlateCheck printerId="atlas" />);
  expect((await screen.findByRole("alert")).textContent).toContain("Printer not found");
  screen.getByRole("link", { name: "Back to Printers" });
  api.route(`GET ${path}`, () => {
    throw new Error("offline");
  });
  await userEvent.click(button("Reload"));
  await screen.findByText(/Check your connection/);
  api.route(`GET ${path}`, { status: 401 });
  await userEvent.click(button("Reload"));
  await screen.findByText(/session ended/);
  expect(api.navigations().at(-1)).toContain("/login");
});
