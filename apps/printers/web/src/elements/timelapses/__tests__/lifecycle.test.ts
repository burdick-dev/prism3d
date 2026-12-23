import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { library, status, vase, visit } from "./fixture";

test("a gallery refresh preserves keyboard focus on the same recording after it moves", async () => {
  const box = { ...vase, name: "Box", id: "box" };
  const view = visit([vase, box, { ...vase, name: "Capturing", id: "active", state: "capturing" }]);
  const { screen } = view;
  const first = within(await screen.findByRole("article", { name: "Box" }));
  first.getByRole<HTMLButtonElement>("button", { name: "Edit" }).focus();
  view.route("GET", "", () => library([box, { ...vase, name: "Renamed vase" }]));
  await screen.findByRole("article", { name: "Renamed vase" }, { timeout: 4_000 });
  const next = within(screen.getByRole("article", { name: "Box" }));
  expect(view.doc.activeElement).toBe(next.getByRole("button", { name: "Edit" }));
});

test("a server denial clears the cached library and releases an open player", async () => {
  const view = visit([vase]);
  await view.click("View print");
  const video = view.screen.getByLabelText<HTMLVideoElement>(vase.name);
  view.route("GET", "", () => status(401));
  fireEvent.error(video);
  await waitFor(() => expect(view.screen.getByRole("alert").getAttribute("data-error")).toBe("signed_out"));
  expect(view.screen.queryByRole("link", { name: "Download MP4" })).toBeNull();
  expect(video.hasAttribute("src")).toBe(false);
});

test("a denied mutation clears stale capture settings even while a fresh check is pending", async () => {
  const view = visit([], { view: "settings" });
  await view.screen.findByRole("combobox", { name: "Atlas" });
  await view.select("Atlas", "bambu");
  const delayed = Promise.withResolvers<Response>();
  view.route("GET", "", () => delayed.promise);
  view.route("PUT", "/settings", () => status(403));
  await view.click("Apply to new prints");
  const alert = await view.screen.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("forbidden");
  expect(view.screen.queryByRole("combobox", { name: "Atlas" })).toBeNull();
  delayed.resolve(status(403));
});

test("an unavailable app and a malformed library do not look like an empty gallery", async () => {
  const missing = visit([], { installed: false });
  expect((await missing.screen.findByRole("alert")).getAttribute("data-error")).toBe("not_installed");
  expect(missing.calls).toHaveLength(0);
  const view = visit([], { initialRead: () => Response.json({ printers: [], clips: [{ ...vase, revision: null }] }) });
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(view.screen.queryByRole("heading", { name: "No timelapses yet" })).toBeNull();
});
