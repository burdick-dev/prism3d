import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Shell } from "../shell";

// Whether the navigation is shown at a phone width is in e2e/workshop.spec.ts.
describe("the shell's navigation", () => {
  test("Filament opens the filament app", () => {
    render(
      <Shell current="Printers">
        <p>Page</p>
      </Shell>,
    );
    expect(screen.getByRole("link", { name: "Filament" }).getAttribute("href")).toBe("/filament");
  });

  test("Projects opens the bundled Projects app", () => {
    render(
      <Shell current="Printers">
        <p>Page</p>
      </Shell>,
    );
    expect(screen.getByRole("link", { name: "Projects" }).getAttribute("href")).toBe("/projects/");
  });
});

describe("the shell's menu button", () => {
  test("reports whether it is open, and Escape closes it back onto the button", async () => {
    const user = userEvent.setup();
    render(
      <Shell current="Printers">
        <p>Page</p>
      </Shell>,
    );
    const menu = screen.getByRole("button", { name: "Menu" });
    const nav = screen.getByRole("navigation");
    expect(menu.getAttribute("aria-controls")).toBe(nav.id);
    expect(menu.getAttribute("aria-expanded")).toBe("false");

    await user.click(menu);
    expect(menu.getAttribute("aria-expanded")).toBe("true");

    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("link", { name: "Printers" }));
    await user.keyboard("{Escape}");
    expect(menu.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(menu);
  });
});
