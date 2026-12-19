import { afterEach, describe, expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Shell } from "../shell";

afterEach(() => localStorage.removeItem("prism3d.sidebar"));

// Responsive layout and browser focus behavior also run in e2e/navigation.spec.ts.
describe("the shell's navigation", () => {
  test("Filament opens the filament app", () => {
    render(
      <Shell current="Printers">
        <p>Page</p>
      </Shell>,
    );
    expect(screen.getByRole("link", { name: "Filament" }).getAttribute("href")).toBe("/filament");
  });

  test("Library opens saved projects and Workspace opens personal work, not Discover", () => {
    render(
      <Shell current="Printers">
        <p>Page</p>
      </Shell>,
    );
    expect(screen.getByRole("link", { name: "Library" }).getAttribute("href")).toBe("/projects/library");
    expect(screen.getByRole("link", { name: "Workspace" }).getAttribute("href")).toBe("/projects/workspace");
    expect(screen.queryByRole("link", { name: "Projects" })).toBeNull();
  });

  test("keeps the same destinations and active page after collapsing and mounting another page", async () => {
    const user = userEvent.setup();
    const first = render(<Shell current="Library">Library page</Shell>);
    const collapse = screen.getByRole("button", { name: "Collapse sidebar" });
    await user.click(collapse);
    const expand = screen.getByRole("button", { name: "Expand sidebar" });
    expect(document.activeElement).toBe(expand);
    expect(screen.getByRole("link", { name: "Library", current: "page" })).toBeTruthy();
    first.unmount();

    render(<Shell current="Settings">Settings page</Shell>);
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    expect(screen.getByRole("button", { name: "Expand sidebar" })).toBeTruthy();
    expect(nav.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
      "/",
      "/filament",
      "/projects/library",
      "/projects/workspace",
      "/settings",
    ]);
    expect(nav.getByRole("link", { name: "Settings", current: "page" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Expand sidebar" }));
    expect(screen.getByRole("button", { name: "Collapse sidebar" })).toBeTruthy();
  });

  test("a collapsed destination shows a pointer label that can be dismissed", async () => {
    const user = userEvent.setup();
    render(<Shell current="Printers">Printers page</Shell>);
    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    await user.hover(screen.getByRole("link", { name: "Printers" }));
    expect(screen.getByRole("tooltip", { name: "Printers" })).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  test("the standalone Projects app still offers only its own destinations", () => {
    render(
      <Shell current="Workspace" standaloneProjects>
        Projects page
      </Shell>,
    );
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    expect(nav.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
      "/projects/library",
      "/projects/workspace",
      "/settings",
    ]);
    expect(nav.getByRole("link", { name: "Workspace", current: "page" })).toBeTruthy();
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

    act(() => screen.getByRole("link", { name: "Printers" }).focus());
    expect(document.activeElement).toBe(screen.getByRole("link", { name: "Printers" }));
    await user.keyboard("{Escape}");
    expect(menu.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(menu);
  });

  test("an outside click closes the menu and leaves focus on the clicked control", async () => {
    const user = userEvent.setup();
    render(
      <Shell current="Printers">
        <button type="button">Page action</button>
      </Shell>,
    );
    const menu = screen.getByRole("button", { name: "Menu" });
    await user.click(menu);
    act(() => screen.getByRole("link", { name: "Printers" }).focus());
    const action = screen.getByRole("button", { name: "Page action" });
    await user.click(action);
    expect(menu.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(action);
  });

  test("dismissing the menu onto blank content restores focus to its button", async () => {
    const user = userEvent.setup();
    render(<Shell current="Printers">Page content</Shell>);
    await user.click(screen.getByRole("button", { name: "Menu" }));
    act(() => screen.getByRole("link", { name: "Printers" }).focus());
    await user.click(screen.getByRole("main"));
    const menu = screen.getByRole("button", { name: "Menu" });
    expect(menu.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(menu);
  });

  test("choosing a destination closes the menu before leaving the page", async () => {
    const user = userEvent.setup();
    render(<Shell current="Printers">Page content</Shell>);
    await user.click(screen.getByRole("button", { name: "Menu" }));
    const library = screen.getByRole("link", { name: "Library" });
    // Keep the old page mounted to observe focus before the browser follows the link.
    library.addEventListener("click", (event) => event.preventDefault(), { once: true });
    await user.click(library);
    const menu = screen.getByRole("button", { name: "Menu" });
    expect(menu.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(menu);
  });

  test("tabbing out of the menu closes it without pulling focus back", async () => {
    const user = userEvent.setup();
    render(
      <Shell current="Printers">
        <button type="button">Page action</button>
      </Shell>,
    );
    await user.click(screen.getByRole("button", { name: "Menu" }));
    act(() => screen.getByRole("link", { name: "Settings" }).focus());
    await user.tab();
    expect(screen.getByRole("button", { name: "Menu" }).getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Page action" }));
  });
});
