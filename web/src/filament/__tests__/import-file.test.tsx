import { afterEach, describe, expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FILE, openImport, PREVIEW, preview } from "./import-fixtures";

const next = () => screen.getByRole("button", { name: "Next: filaments" });
const file = (text = FILE, name = "spools.csv") => new File([text], name, { type: "text/csv" });

async function chooseFile(user: ReturnType<typeof userEvent.setup>, chosen = file()) {
  await user.upload(screen.getByLabelText(/Choose (a|another) file/), chosen);
}

const realMatchMedia = window.matchMedia;
afterEach(() => {
  window.matchMedia = realMatchMedia;
});

describe("importing spools: the file", () => {
  test("a phone has no Import spools; importing is for a wider screen", async () => {
    window.matchMedia = ((query: string) => ({
      matches: true,
      media: query,
      addEventListener() {},
      removeEventListener() {},
    })) as unknown as typeof window.matchMedia;
    openImport("/filament/spools");

    expect(await screen.findByRole("link", { name: "+ Add" })).toBeTruthy();
    expect(screen.queryByRole("link", { name: /^Import/ })).toBeNull();
  });

  test("My spools has Import spools beside Add a spool, and Cancel goes back", async () => {
    const user = userEvent.setup();
    openImport("/filament/spools");

    await user.click(await screen.findByRole("link", { name: "Import spools" }));

    expect(await screen.findByRole("heading", { level: 1, name: "Import spools" })).toBeTruthy();
    expect(window.location.pathname).toBe("/filament/import");
    expect(screen.getByRole("listitem", { current: "step" }).textContent).toBe("1File");
    expect(next()).toHaveProperty("disabled", true);
    await user.click(screen.getByRole("link", { name: "Cancel" }));
    expect(window.location.pathname).toBe("/filament/spools");
  });

  test("the file and its app are previewed, and how it comes in is shown", async () => {
    const user = userEvent.setup();
    const api = openImport();

    await chooseFile(user);
    expect(await screen.findByText("Choose which kind of file it is.")).toBeTruthy();
    expect(next()).toHaveProperty("disabled", true);
    await user.click(screen.getByRole("radio", { name: /^3D Filament Profiles/ }));

    expect(await screen.findByText("3D Filament Profiles CSV · 14 spools · 9 filaments")).toBeTruthy();
    expect(api.sent("POST", "/api/filament/import/preview")[0]?.body).toEqual({
      source: "filament_profiles",
      file: FILE,
    });
    expect(screen.getByText("spools.csv")).toBeTruthy();
    const how = screen.getByRole("region", { name: "How it comes in" });
    expect(within(how).getByText("New spools are numbered from #40.")).toBeTruthy();
    expect(within(how).getByText(/Spools marked Refill come in as bought as a refill/)).toBeTruthy();
    expect(within(how).getByText(/3 of 8 prices have no currency/)).toBeTruthy();
    expect((within(how).getByRole("combobox", { name: "Currency" }) as HTMLSelectElement).value).toBe("USD");
    expect(within(how).getByRole("checkbox", { name: /Bring in the 2 used-up spools too/ })).toHaveProperty(
      "checked",
      true,
    );
    expect(next()).toHaveProperty("disabled", false);
  });

  test("a JSON file reads as JSON, and the file's own currency is the preset", async () => {
    const user = userEvent.setup();
    const euros = {
      ...preview,
      file: { ...preview.file, prices: { priced: 1, without_currency: 1, currency: "CHF" } },
    };
    openImport("/filament/import", {
      [PREVIEW]: { body: { ...euros, refills: [], file: { ...euros.file, used_up: 0 } } },
    });

    await user.click(screen.getByRole("radio", { name: /^Spoolman export/ }));
    await chooseFile(user, file('[{"id": 1}]', "spools.json"));

    expect(await screen.findByText("Spoolman JSON · 14 spools · 9 filaments")).toBeTruthy();
    expect((screen.getByRole("combobox", { name: "Currency" }) as HTMLSelectElement).value).toBe("CHF");
    expect(screen.queryByText(/Spools marked Refill/)).toBeNull();
    expect(screen.queryByRole("checkbox", { name: /used-up/ })).toBeNull();
  });

  test("a file the service cannot read is refused in its words", async () => {
    const user = userEvent.setup();
    openImport("/filament/import", {
      [PREVIEW]: { status: 422, body: { error: "This is not a spool export from Spoolman." } },
    });

    await user.click(screen.getByRole("radio", { name: /^Spoolman export/ }));
    await chooseFile(user);

    expect((await screen.findByRole("alert")).textContent).toBe("This is not a spool export from Spoolman.");
    expect(next()).toHaveProperty("disabled", true);
    expect(screen.queryByRole("region", { name: "How it comes in" })).toBeNull();
  });
});
