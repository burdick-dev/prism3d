import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { notices } from "../data/requests";
import { coreOneModel, genericModel as generic, u1Model } from "./fixtures";
import { openAdd, workshop } from "./workshop-api";

describe("adding a printer", () => {
  test("sends the chosen model and fields as JSON, then returns to the list", async () => {
    const api = workshop([]);
    api.route("POST /api/printers", { status: 201, body: { id: "9" } });
    const user = await openAdd();
    await user.click(await screen.findByRole("combobox", { name: "Model" }));
    await user.click(screen.getByRole("option", { name: /Other Moonraker printer/ }));
    await user.type(screen.getByLabelText("Printer name"), "Bench");
    await user.type(screen.getByRole("textbox", { name: /Location/ }), "Workshop");
    await user.type(screen.getByLabelText("Address"), "bench.local");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect(await screen.findByRole("heading", { name: "Printers" })).toBeTruthy();
    expect(nth(api.sent("POST", "/api/printers"), 0).body).toEqual({
      model: "other-moonraker",
      name: "Bench",
      location: "Workshop",
      address: "bench.local",
      camera_source: "automatic",
      token: "",
    });
  });

  test("keeps the form open and explains a refused API key", async () => {
    const api = workshop([]);
    api.route("POST /api/printers", { status: 422, body: { error: "token_refused" } });
    const user = await openAdd();
    await user.type(screen.getByLabelText("Printer name"), "U1");
    await user.type(screen.getByLabelText("Address"), "u1.local");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.keyRefused);
    expect(screen.getByRole("heading", { name: "Add printer" })).toBeTruthy();
  });

  test("keeps the form open and explains a refused location", async () => {
    const api = workshop([]);
    api.route("POST /api/printers", { status: 422, body: { error: "location" } });
    const user = await openAdd();
    await user.type(screen.getByLabelText("Printer name"), "U1");
    await user.type(screen.getByLabelText("Address"), "u1.local");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toContain("80 characters or fewer");
    expect(screen.getByRole("heading", { name: "Add printer" })).toBeTruthy();
  });

  test("says the request never arrived when the network fails", async () => {
    const api = workshop([]);
    api.route("POST /api/printers", () => {
      throw new Error("offline");
    });
    const user = await openAdd();
    await user.type(screen.getByLabelText("Printer name"), "U1");
    await user.type(screen.getByLabelText("Address"), "u1.local");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.lost);
  });

  test("cancel returns to the list without sending anything", async () => {
    const api = workshop([]);
    const user = await openAdd();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(await screen.findByRole("heading", { name: "Printers" })).toBeTruthy();
    expect(api.sent("POST", "/api/printers")).toEqual([]);
  });
});

describe("adding a Prusa", () => {
  test("a Prusa can be added with its API key", async () => {
    const api = fakeApi({
      "GET /api/printers": { body: [] },
      "GET /api/printer-models": { body: [u1Model, coreOneModel, generic] },
      "POST /api/printers": { status: 201, body: { id: "9" } },
    });
    const user = await openAdd();
    await user.click(await screen.findByRole("combobox", { name: "Printer type" }));
    await user.click(screen.getByRole("option", { name: /PrusaLink/ }));
    await user.type(screen.getByLabelText("Printer name"), "Core");
    await user.type(screen.getByLabelText("Address"), "core-one.local");
    await user.type(screen.getByLabelText("API key"), "prusa-key");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers"), 0).body).toEqual({
      model: "prusa-core-one",
      name: "Core",
      location: "",
      address: "core-one.local",
      token: "prusa-key",
    });
  });
});
