import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { fileText, preview } from "../../../import/__tests__/sample";
import { next, radio, select, upload } from "./actions";
import { mountImport, previewRequest, resetImport } from "./fixture";

afterEach(resetImport);

test("the first step cancels to the remembered My spools address", async () => {
  sessionStorage.setItem("prism3d.filament.search:/filament/spools", "?q=PLA");
  const { shown } = await mountImport();
  expect(shown.shadowRoot).toBeNull();
  expect(screen.getByRole("listitem", { current: "step" }).getAttribute("data-status")).toBe("current");
  expect(next().disabled).toBe(true);
  const cancel = screen.getByRole("link", { name: "Cancel" });
  expect(cancel.getAttribute("href")).toBe("/filament/spools?q=PLA");
  fireEvent.click(cancel);
  expect(window.location.pathname + window.location.search).toBe("/filament/spools?q=PLA");
});

test("a direct visit on a phone still opens the wizard with its compact step indicator and sections", async () => {
  await mountImport({}, { narrow: true });
  expect(screen.queryByRole("list", { name: "Steps" })).toBeNull();
  expect(screen.getByRole("navigation", { name: "Filament" }).getAttribute("aria-label")).toBe("Filament");
  expect(next().disabled).toBe(true);
});

test("an unverified visitor cannot open a file to import", async () => {
  await mountImport({}, { access: "signed-out" });
  const status = screen.getByRole("status", { name: "Import access required" });
  expect(within(status).getByRole("link", { name: "Sign in" }).getAttribute("href")).not.toBeNull();
  expect(screen.queryByLabelText("Choose a file")).toBeNull();
});

test("a file picked first is previewed with the source chosen afterward", async () => {
  const { sent } = await mountImport();
  upload();
  expect(next().disabled).toBe(true);
  fireEvent.click(radio(/^3D Filament Profiles/));

  const how = await screen.findByRole("region", { name: "How it comes in" });
  expect(sent(previewRequest)).toEqual({ source: "filament_profiles", file: fileText });
  expect(select("Currency").value).toBe("USD");
  expect(within(how).getByRole("checkbox", { name: /Bring in the 2 used-up spools too/ })).toHaveProperty(
    "checked",
    true,
  );
  expect(next().disabled).toBe(false);
});

test("a JSON export keeps its non-default currency and has no used-up choice if none are in the file", async () => {
  const result = {
    ...preview,
    refills: [],
    file: { ...preview.file, used_up: 0, prices: { priced: 1, without_currency: 1, currency: "CHF" } },
  };
  const { sent } = await mountImport({ [previewRequest]: { body: result } });
  fireEvent.click(radio(/^Spoolman export/));
  upload(new File(['[{"id": 1}]'], "spools.json"));

  await screen.findByRole("region", { name: "How it comes in" });
  expect(sent(previewRequest)).toEqual({ source: "spoolman", file: '[{"id": 1}]' });
  expect(select("Currency").value).toBe("CHF");
  expect(screen.queryByRole("checkbox", { name: /used-up/ })).toBeNull();
});

test("a refused file blocks advancement, and another source can recover the same file", async () => {
  const { route } = await mountImport({
    [previewRequest]: { status: 422, body: { error: "This is not a spool export from Spoolman." } },
  });
  fireEvent.click(radio(/^Spoolman export/));
  upload();

  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("preview-failed");
  expect(next().disabled).toBe(true);
  expect(screen.queryByRole("region", { name: "How it comes in" })).toBeNull();
  route(previewRequest, { body: preview });
  fireEvent.click(radio(/^3D Filament Profiles/));
  await waitFor(() => expect(next().disabled).toBe(false));
  expect(screen.queryByRole("alert")).toBeNull();
});
