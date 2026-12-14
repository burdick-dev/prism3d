import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FILE, IMPORT, openImport } from "./import-fixtures";

type User = ReturnType<typeof userEvent.setup>;

const button = (name: string) => screen.getByRole("button", { name });
const upload = (user: User, file: File) => user.upload(screen.getByLabelText(/Choose (a|another) file/), file);

/** A file whose text arrives when the test says, as a large file read from a slow disk. */
function slowFile(name: string, text = FILE) {
  const file = new File([text], name, { type: "text/csv" });
  let arrive = () => {};
  const read = new Promise<string>((resolve) => {
    arrive = () => resolve(text);
  });
  Object.defineProperty(file, "text", { value: () => read });
  return { file, arrive };
}

describe("importing spools: a file still being read", () => {
  test("a source chosen while the file is read is kept", async () => {
    const user = userEvent.setup();
    const api = openImport();
    const slow = slowFile("spools.csv");

    await upload(user, slow.file);
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
    slow.arrive();

    expect(await screen.findByText("3D Filament Profiles CSV · 14 spools · 9 filaments")).toBeTruthy();
    expect(screen.getByRole("radio", { name: /^3D Filament Profiles/ })).toHaveProperty("checked", true);
    expect(button("Next: filaments")).toHaveProperty("disabled", false);
    expect(api.sent("POST", "/api/filament/import/preview").at(-1)?.body).toEqual({
      source: "filament_profiles",
      file: FILE,
    });
  });

  test("of two files chosen, the second is used even when the first is read last", async () => {
    const user = userEvent.setup();
    openImport();
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
    const first = slowFile("first.csv");

    await upload(user, first.file);
    await upload(user, new File([FILE], "second.csv", { type: "text/csv" }));
    await screen.findByText("3D Filament Profiles CSV · 14 spools · 9 filaments");
    first.arrive();
    await user.click(screen.getByRole("radio", { name: /^Spoolman export/ }));
    await screen.findByText("Spoolman CSV · 14 spools · 9 filaments");

    expect(screen.getByText("second.csv")).toBeTruthy();
    expect(screen.queryByText("first.csv")).toBeNull();
  });
});

describe("importing spools: a file that cannot be read", () => {
  test("says so, keeps nothing of it, and another file can be chosen", async () => {
    const user = userEvent.setup();
    openImport();
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
    const broken = new File([FILE], "broken.csv", { type: "text/csv" });
    Object.defineProperty(broken, "text", { value: () => Promise.reject(new Error("unreadable")) });

    await upload(user, broken);

    expect(await screen.findByText("The file could not be read.")).toBeTruthy();
    expect(screen.queryByText("broken.csv")).toBeNull();
    expect(button("Next: filaments")).toHaveProperty("disabled", true);
    await upload(user, new File([FILE], "spools.csv", { type: "text/csv" }));
    expect(await screen.findByText("3D Filament Profiles CSV · 14 spools · 9 filaments")).toBeTruthy();
    expect(screen.queryByText("The file could not be read.")).toBeNull();
  });
});

describe("importing spools: going back while Import runs", () => {
  test("an import that ends after another file is chosen leaves that file's import alone", async () => {
    const user = userEvent.setup();
    let answer = () => {};
    openImport("/filament/import", {
      [IMPORT]: () =>
        new Promise((resolve) => {
          answer = () => resolve({ status: 201, body: { spools: 12, codes: ["F4JTZ"] } });
        }),
    });
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
    await upload(user, new File([FILE], "spools.csv", { type: "text/csv" }));
    await user.click(await screen.findByRole("button", { name: "Next: filaments" }));
    await user.click(button("Next: places"));
    await user.click(button("Next: check"));
    await user.click(button("Import 12 spools"));
    expect(await screen.findByRole("button", { name: "Importing…" })).toHaveProperty("disabled", true);

    for (let step = 0; step < 3; step++) await user.click(button("Back"));
    await upload(user, new File([FILE], "other.csv", { type: "text/csv" }));
    await screen.findByText("other.csv");
    await screen.findByText("3D Filament Profiles CSV · 14 spools · 9 filaments");
    answer();
    await user.click(screen.getByRole("radio", { name: /^Spoolman export/ }));
    await screen.findByText("Spoolman CSV · 14 spools · 9 filaments");

    expect(window.location.pathname).toBe("/filament/import");
    expect(screen.getByRole("listitem", { current: "step" }).textContent).toBe("1File");
    expect(button("Next: filaments")).toHaveProperty("disabled", false);
  });
});

describe("importing spools: leaving while Import runs", () => {
  test("an import that ends after you went to another page leaves you there", async () => {
    const user = userEvent.setup();
    let answer = () => {};
    openImport("/filament/import", {
      [IMPORT]: () =>
        new Promise((resolve) => {
          answer = () => resolve({ status: 201, body: { spools: 12, codes: ["F4JTZ"] } });
        }),
    });
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));
    await upload(user, new File([FILE], "spools.csv", { type: "text/csv" }));
    await user.click(await screen.findByRole("button", { name: "Next: filaments" }));
    await user.click(button("Next: places"));
    await user.click(button("Next: check"));
    await user.click(button("Import 12 spools"));
    await screen.findByRole("button", { name: "Importing…" });

    await user.click(screen.getByRole("link", { name: "← My spools" }));
    await user.click(await screen.findByRole("link", { name: "Catalog" }));
    const unread = "The filament catalog could not be read. Reload the page to try again.";
    await screen.findByText(unread);
    answer();
    await user.click(screen.getByText(unread));

    expect(window.location.pathname).toBe("/filament/catalog");
  });
});
