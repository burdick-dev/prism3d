import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { fileText, preview } from "../../../import/__tests__/sample";
import { button, click, next, radio, toCheck, upload } from "./actions";
import { importRequest, mountImport, previewRequest, resetImport } from "./fixture";

afterEach(resetImport);

function slowFile(name: string) {
  const content = Promise.withResolvers<string>();
  const file = new File([fileText], name);
  Object.defineProperty(file, "text", { value: () => content.promise });
  return { file, finish: () => content.resolve(fileText) };
}

test("a source changed during disk read applies to the file once it arrives", async () => {
  const { sent } = await mountImport();
  const slow = slowFile("spools.csv");
  upload(slow.file);
  fireEvent.click(radio(/^3D Filament Profiles/));
  expect(next().disabled).toBe(true);
  slow.finish();

  await waitFor(() => expect(next().disabled).toBe(false));
  expect(radio(/^3D Filament Profiles/).checked).toBe(true);
  expect(sent(previewRequest)).toEqual({ source: "filament_profiles", file: fileText });
});

test("the second file wins even when the first disk read completes last", async () => {
  const { sent } = await mountImport();
  const slow = slowFile("first.csv");
  const latest = `${fileText}m2,Acme,PLA,Red\n`;
  fireEvent.click(radio(/^3D Filament Profiles/));
  upload(slow.file);
  upload(new File([latest], "second.csv"));
  await waitFor(() => expect(next().disabled).toBe(false));
  slow.finish();
  fireEvent.click(radio(/^Spoolman export/));
  await waitFor(() => expect(next().disabled).toBe(false));

  expect(sent(previewRequest)).toEqual({ source: "spoolman", file: latest });
});

test("a file unreadable on disk leaves nothing to advance with and the next file recovers", async () => {
  await mountImport();
  const broken = new File([fileText], "broken.csv");
  Object.defineProperty(broken, "text", { value: () => Promise.reject(new Error("unreadable")) });
  fireEvent.click(radio(/^3D Filament Profiles/));
  upload(broken);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("file-unreadable");
  expect(next().disabled).toBe(true);
  expect(screen.getByLabelText("Choose a file")).toBeInstanceOf(HTMLInputElement);
  upload();
  await waitFor(() => expect(next().disabled).toBe(false));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a superseded preview does not block the new file or apply its old draft", async () => {
  const slow = Promise.withResolvers<{ body: typeof preview }>();
  const started = Promise.withResolvers<void>();
  const initial = {
    [previewRequest]: () => {
      started.resolve();
      return slow.promise;
    },
  };
  const { route } = await mountImport(initial);
  fireEvent.click(radio(/^3D Filament Profiles/));
  upload(new File([fileText], "first.csv"));
  await started.promise;
  const later = { ...preview, file: { ...preview.file, prices: { priced: 1, without_currency: 1, currency: "GBP" } } };
  route(previewRequest, { body: later });
  upload(new File([fileText], "second.csv"));
  await screen.findByRole("region", { name: "How it comes in" });
  slow.resolve({ body: preview });
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Currency" }).value).toBe("GBP");
});

const saved = { status: 201, body: { spools: 12, codes: ["F4JTZ"] } };

test("an import that finishes after replacing the file does not finish the new wizard", async () => {
  const saving = Promise.withResolvers<typeof saved>();
  await mountImport({ [importRequest]: () => saving.promise });
  await toCheck();
  click("Import 12 spools");
  expect((await screen.findByRole<HTMLButtonElement>("button", { name: "Importing…" })).disabled).toBe(true);
  for (const previous of ["Next: check", "Next: places", "Next: filaments"]) {
    click("Back");
    await screen.findByRole("button", { name: previous });
  }

  upload(new File([fileText], "other.csv"));
  await waitFor(() => expect(next().disabled).toBe(false));
  saving.resolve(saved);
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(window.location.pathname).toBe("/filament/import");
  expect(next().disabled).toBe(false);
});

test("leaving while Import is in flight leaves the new destination alone", async () => {
  const saving = Promise.withResolvers<typeof saved>();
  const { shown } = await mountImport({ [importRequest]: () => saving.promise });
  await toCheck();
  click("Import 12 spools");
  await screen.findByRole("button", { name: "Importing…" });
  fireEvent.click(screen.getByRole("link", { name: "← My spools" }));
  shown.remove();
  window.history.pushState(null, "", "/filament/catalog");

  saving.resolve(saved);
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(window.location.pathname).toBe("/filament/catalog");
});

test("a hidden import's success navigates only when its verified session is visible again", async () => {
  const loading = Promise.withResolvers<{ body: typeof preview }>();
  const saving = Promise.withResolvers<typeof saved>();
  const { shown } = await mountImport({
    [previewRequest]: () => loading.promise,
    [importRequest]: () => saving.promise,
  });
  fireEvent.click(radio(/^3D Filament Profiles/));
  upload();
  shown.active = false;
  await shown.updateComplete;
  loading.resolve({ body: preview });
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(screen.queryByRole("button", { name: "Next: filaments" })).toBeNull();
  shown.active = true;
  await waitFor(() => expect(next().disabled).toBe(false));
  for (const [name, after] of [
    ["Next: filaments", "Next: places"],
    ["Next: places", "Next: check"],
    ["Next: check", "Import 12 spools"],
  ] as const) {
    click(name);
    await screen.findByRole("button", { name: after });
  }
  click("Import 12 spools");
  await screen.findByRole("button", { name: "Importing…" });
  shown.active = false;
  await shown.updateComplete;
  saving.resolve(saved);
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(window.location.pathname).toBe("/filament/import");
  shown.active = true;
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
});

test("a replaced session cannot see the in-flight file or its eventual preview", async () => {
  const loading = Promise.withResolvers<{ body: typeof preview }>();
  const { shown, runtime } = await mountImport({ [previewRequest]: () => loading.promise });
  fireEvent.click(radio(/^3D Filament Profiles/));
  upload();
  runtime.setSession(null);
  shown.active = false;
  await shown.updateComplete;
  runtime.setSession({ epoch: 42, access: { role: "member", profile: "other", version: 1, printer_ids: null } });
  shown.active = true;
  await shown.updateComplete;
  loading.resolve({ body: preview });

  expect(button("Next: filaments").disabled).toBe(true);
  expect(radio(/^3D Filament Profiles/).checked).toBe(false);
  expect(screen.queryByRole("region", { name: "How it comes in" })).toBeNull();
});
