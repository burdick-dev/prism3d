import { afterEach, describe, expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { GlobalWindow } from "happy-dom";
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

  test("keeps the main destinations in the rail but leaves Settings in the expanded footer", async () => {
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
    ]);
    expect(screen.queryByRole("link", { name: "Settings" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Expand sidebar" }));
    expect(screen.getByRole("link", { name: "Settings", current: "page" }).getAttribute("href")).toBe("/settings");
    expect(nav.queryByRole("link", { name: "Settings" })).toBeNull();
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

  test("the rail's Expand sidebar control has its own dismissible hover label", async () => {
    const user = userEvent.setup();
    render(<Shell current="Printers">Printers page</Shell>);
    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    const expand = screen.getByRole("button", { name: "Expand sidebar" });
    await user.unhover(expand);
    await user.hover(expand);
    expect(screen.getByRole("tooltip", { name: "Expand sidebar" })).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(screen.getByRole("button", { name: "Expand sidebar" })).toBe(expand);
  });

  test("the expanded sidebar links to Prism3D on GitHub, and the rail omits that link", async () => {
    const user = userEvent.setup();
    render(
      <Shell current="Workspace" standaloneProjects>
        Projects page
      </Shell>,
    );
    const help = screen.getByRole("link", { name: "Prism3D on GitHub" });
    expect(help.getAttribute("href")).toBe("https://github.com/burdick-dev/prism3d");
    await user.hover(help);
    expect(screen.getByRole("tooltip", { name: "Prism3D on GitHub" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    expect(screen.queryByRole("link", { name: "Prism3D on GitHub" })).toBeNull();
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
    ]);
    expect(nav.getByRole("link", { name: "Workspace", current: "page" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Settings" }).getAttribute("href")).toBe("/settings");
  });
});

describe("the expanded sidebar's About disclosure", () => {
  test("About opens in standalone Projects without moving focus and is omitted from the rail", async () => {
    const user = userEvent.setup();
    render(
      <Shell current="Workspace" standaloneProjects>
        Projects page
      </Shell>,
    );
    const about = screen.getByRole("button", { name: "About Prism3D" });
    const panel = () => screen.queryByRole("region", { name: "About Prism3D" });
    expect(about.getAttribute("aria-expanded")).toBe("false");
    expect(panel()).toBeNull();

    await user.click(about);
    expect(document.activeElement).toBe(about);
    expect(about.getAttribute("aria-expanded")).toBe("true");
    expect(about.getAttribute("aria-controls")).toBe(screen.getByRole("region", { name: "About Prism3D" }).id);
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("link", { name: /^Report an issue/ }));
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(about);
    expect(panel()).toBeNull();

    await user.keyboard("{Enter}");
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(document.activeElement).toBe(about);
    expect(panel()).toBeNull();
    await user.keyboard("{Enter}");
    await user.keyboard("{Enter}");
    expect(panel()).toBeNull();

    await user.click(about);
    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    expect(screen.queryByRole("button", { name: "About Prism3D" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Expand sidebar" }));
    expect(screen.getByRole("button", { name: "About Prism3D" }).getAttribute("aria-expanded")).toBe("false");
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

  test("focus leaving the menu closes it without pulling focus back", async () => {
    const user = userEvent.setup();
    render(
      <Shell current="Printers">
        <button type="button">Page action</button>
      </Shell>,
    );
    await user.click(screen.getByRole("button", { name: "Menu" }));
    const menu = within(screen.getByRole("navigation", { name: "Main" }));
    act(() => menu.getByRole("link", { name: "Settings" }).focus());
    const action = screen.getByRole("button", { name: "Page action" });
    // The browser test checks the tab order with the desktop-only controls hidden by CSS.
    act(() => action.focus());
    expect(screen.getByRole("button", { name: "Menu" }).getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(action);
  });
});

test.each([
  ["the Settings link", "Settings", false],
  ["the Settings link after the browser blurs it", "Settings", true],
  ["the Close button", "Close", false],
  ["the Library link", "Library", false],
] as const)("resizing the open phone menu preserves focus from %s", async (_, name, blur) => {
  const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
  const user = userEvent.setup();
  happyDOM.setViewport({ width: 390 });
  render(<Shell current="Printers">Page content</Shell>);
  try {
    await user.click(screen.getByRole("button", { name: "Menu" }));
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    const focused = name === "Close" ? screen.getByRole("button", { name }) : nav.getByRole("link", { name });
    act(() => focused.focus());
    act(() => happyDOM.setViewport({ width: 400 }));
    expect(screen.getByRole("button", { name: "Close" }).getAttribute("aria-expanded")).toBe("true");

    // The desktop CSS can hide a focused phone-only control before matchMedia notifies the hook.
    if (blur) act(() => focused.blur());
    act(() => happyDOM.setViewport({ width: 1280 }));
    expect(screen.getByRole("button", { name: "Menu" }).getAttribute("aria-expanded")).toBe("false");
    const expected = name === "Library" ? focused : screen.getByRole("button", { name: "Collapse sidebar" });
    expect(document.activeElement === expected).toBe(true);
  } finally {
    happyDOM.setViewport({ width: innerWidth });
  }
});
