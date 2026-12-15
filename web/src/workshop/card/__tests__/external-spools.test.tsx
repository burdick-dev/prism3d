import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { printer } from "../../__tests__/fixtures";
import type { Slot } from "../../data/printers";
import { PrinterCard } from "../printer-card";

const external = (index: number, loaded: boolean): Slot => ({
  index,
  loaded,
  external: true,
  material: loaded ? "PLA" : null,
  color: loaded ? "#FF6A13" : null,
  holder: `external:${index}`,
});

describe("external spools on the printer card", () => {
  test("show every holder, empty ones too, side by side under one caption", () => {
    render(<PrinterCard printer={printer({ slots: [external(1, true), external(2, false), external(3, true)] })} />);
    const shown = within(screen.getByRole("region", { name: "External" }));
    expect(shown.getAllByText(/^Ext \d$/).map((label) => label.textContent)).toEqual(["Ext 1", "Ext 2", "Ext 3"]);
    expect(shown.getByText("External spools")).toBeTruthy();
    expect(screen.getByRole("region", { name: "External" }).className).toBe("external many");
  });

  test("keep the single external spool beside its caption", () => {
    render(<PrinterCard printer={printer({ slots: [external(1, true)] })} />);
    expect(screen.getByRole("region", { name: "External" }).className).toBe("external");
  });
});
