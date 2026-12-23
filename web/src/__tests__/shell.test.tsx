import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { render as guest } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { GlobalWindow } from "happy-dom";
import { Shell } from "../shell";
import { act, render as admin, screen, within } from "./as-admin";
import { setReleaseFixture } from "./release-fixture";

afterEach(() => localStorage.removeItem("prism3d.sidebar"));

async function render(content: Parameters<typeof admin>[0], mount = admin) {
  const result = mount(content);
  await result.container.querySelector("prism3d-frame")?.updateComplete;
  return result;
}

// Responsive layout and browser focus behavior also run in e2e/navigation.spec.ts.
describe("the shell's navigation", () => {
  test("Filament opens the filament app", async () => {
    await render(
      <Shell current="Printers">
        <p>Page</p>
      </Shell>,
    );
    expect(screen.getByRole("link", { name: "Filament" }).getAttribute("href")).toBe("/filament");
  });

  test("Library opens saved projects and Workspace opens personal work, not Discover", async () => {
    await render(
      <Shell current="Printers">
        <p>Page</p>
      </Shell>,
    );
    expect(screen.getByRole("link", { name: "Library" }).getAttribute("href")).toBe("/library");
    expect(screen.getByRole("link", { name: "Workspace" }).getAttribute("href")).toBe("/workspace");
    expect(screen.queryByRole("link", { name: "Projects" })).toBeNull();
  });

  test("keeps the main destinations in the rail but leaves Settings in the expanded footer", async () => {
    const user = userEvent.setup();
    const first = await render(<Shell current="Library">Library page</Shell>);
    const collapse = screen.getByRole("button", { name: "Collapse sidebar" });
    await user.click(collapse);
    const expand = screen.getByRole("button", { name: "Expand sidebar" });
    expect(document.activeElement).toBe(expand);
    expect(screen.getByRole("link", { name: "Library", current: "page" })).toBeTruthy();
    first.unmount();

    await render(<Shell current="Settings">Settings page</Shell>);
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    expect(screen.getByRole("button", { name: "Expand sidebar" })).toBeTruthy();
    expect(nav.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
      "/",
      "/filament",
      "/library",
      "/workspace",
      "/production",
    ]);
    expect(screen.queryByRole("link", { name: "Settings" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Expand sidebar" }));
    expect(screen.getByRole("link", { name: "Settings", current: "page" }).getAttribute("href")).toBe("/settings");
    expect(nav.queryByRole("link", { name: "Settings" })).toBeNull();
    expect(screen.getByRole("button", { name: "Collapse sidebar" })).toBeTruthy();
  });

  test("a collapsed destination shows a pointer label that can be dismissed", async () => {
    const user = userEvent.setup();
    await render(<Shell current="Printers">Printers page</Shell>);
    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    await user.hover(screen.getByRole("link", { name: "Printers" }));
    expect(screen.getByRole("tooltip", { name: "Printers" })).toBeTruthy();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  test("the rail's Expand sidebar control has its own dismissible hover label", async () => {
    const user = userEvent.setup();
    await render(<Shell current="Printers">Printers page</Shell>);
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
    await render(
      <Shell current="Workspace" product="projects">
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
});

describe("the document's installed apps", () => {
  test("the standalone Projects app still offers only its own destinations", async () => {
    setReleaseFixture(["projects", "settings"]);
    await render(
      <Shell current="Workspace" product="projects">
        Projects page
      </Shell>,
      guest,
    );
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    expect(nav.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual(["/library", "/workspace"]);
    expect(nav.getByRole("link", { name: "Workspace", current: "page" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Settings" }).getAttribute("href")).toBe("/settings");
  });

  test("the frame omits an uninstalled app without changing the product brand", async () => {
    setReleaseFixture(["printers", "settings"]);
    await render(<Shell current="Printers">Page</Shell>);
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    expect(nav.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual(["/"]);
    expect(screen.getByRole("link", { name: "Settings" }).getAttribute("href")).toBe("/settings");
  });
});

describe("Filament by Prism3D", () => {
  beforeEach(() => setReleaseFixture(["filament", "settings"]));

  test("the expanded sidebar keeps Settings separate from inventory and names the installed product", async () => {
    const user = userEvent.setup();
    await render(
      <Shell current="Settings" product="filament">
        Settings page
      </Shell>,
    );
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    expect(nav.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual(["/filament"]);
    expect(nav.queryByRole("link", { current: "page" })).toBeNull();
    expect(screen.getByRole("link", { name: "Settings", current: "page" }).getAttribute("href")).toBe("/settings");
    expect(screen.getByText("Filament by Prism3D")).toBeTruthy();
    expect(screen.getByText("Documentation")).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Documentation" })).toBeNull();

    const about = screen.getByRole("button", { name: "About Filament" });
    act(() => about.focus());
    await user.keyboard("{Enter}");
    const panel = within(screen.getByRole("region", { name: "About Filament" }));
    expect(panel.getByText("Filament by Prism3D")).toBeTruthy();
    expect(document.activeElement).toBe(about);
    await user.tab();
    expect(document.activeElement).toBe(panel.getByRole("link", { name: /^Report an issue/ }));
    await user.keyboard("{Escape}");
    expect(document.activeElement).toBe(about);
    expect(about.getAttribute("aria-expanded")).toBe("false");

    await user.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    expect(screen.queryByRole("button", { name: "About Filament" })).toBeNull();
    expect(screen.queryByRole("link", { name: "Settings" })).toBeNull();
    expect(nav.getByRole("link", { name: "Filament" })).toBeTruthy();
  });

  test.each(["Guest", "Admin"])("the narrow menu shows only destinations for a local %s", async (role) => {
    const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
    const user = userEvent.setup();
    const here = "/filament/spools?low=true#stock";
    window.history.replaceState(null, "", here);
    happyDOM.setViewport({ width: 390 });
    try {
      const isGuest = role === "Guest";
      await render(
        <Shell current="Filament" product="filament">
          My spools
        </Shell>,
        isGuest ? guest : admin,
      );
      if (isGuest) {
        expect(screen.queryByRole("link", { name: "Settings" })).toBeNull();
        expect(screen.getByRole("link", { name: "Sign in" }).getAttribute("href")).toBe(
          `/login?next=${encodeURIComponent(here)}`,
        );
      }
      const menu = screen.getByRole("button", { name: "Menu" });
      await user.click(menu);
      const nav = within(screen.getByRole("navigation", { name: "Main" }));
      const last = isGuest ? "Sign in" : "Settings";
      expect(nav.getAllByRole("link").map((link) => link.textContent)).toEqual(["Filament", last]);
      expect(nav.queryByRole("button", { name: "About Filament" })).toBeNull();
      await user.tab();
      expect(document.activeElement).toBe(nav.getByRole("link", { name: "Filament", current: "page" }));
      await user.tab();
      expect(document.activeElement).toBe(nav.getByRole("link", { name: last }));
      await user.keyboard("{Escape}");
      expect(menu.getAttribute("aria-expanded")).toBe("false");
      expect(document.activeElement).toBe(menu);
    } finally {
      happyDOM.setViewport({ width: innerWidth });
    }
  });
});

describe("the expanded sidebar's About disclosure", () => {
  test("About opens in standalone Projects without moving focus and is omitted from the rail", async () => {
    const user = userEvent.setup();
    await render(
      <Shell current="Workspace" product="projects">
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
    await render(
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
    await render(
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
    await render(<Shell current="Printers">Page content</Shell>);
    await user.click(screen.getByRole("button", { name: "Menu" }));
    act(() => screen.getByRole("link", { name: "Printers" }).focus());
    await user.click(screen.getByRole("main"));
    const menu = screen.getByRole("button", { name: "Menu" });
    expect(menu.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(menu);
  });

  test("choosing a destination closes the menu before leaving the page", async () => {
    const user = userEvent.setup();
    await render(<Shell current="Printers">Page content</Shell>);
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
    const { container } = await render(
      <Shell current="Printers">
        <button type="button">Page action</button>
      </Shell>,
    );
    await user.click(screen.getByRole("button", { name: "Menu" }));
    const menu = within(screen.getByRole("navigation", { name: "Main" }));
    act(() => menu.getByRole("link", { name: "Settings" }).focus());
    const action = screen.getByRole("button", { name: "Page action" });
    // The browser test checks the tab order with the desktop-only controls hidden by CSS.
    action.focus();
    await container.querySelector("prism3d-frame")?.updateComplete;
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
  const { container } = await render(<Shell current="Printers">Page content</Shell>);
  try {
    await user.click(screen.getByRole("button", { name: "Menu" }));
    const nav = within(screen.getByRole("navigation", { name: "Main" }));
    const focused = name === "Close" ? screen.getByRole("button", { name }) : nav.getByRole("link", { name });
    act(() => focused.focus());
    act(() => happyDOM.setViewport({ width: 400 }));
    expect(screen.getByRole("button", { name: "Close" }).getAttribute("aria-expanded")).toBe("true");

    // The desktop CSS can hide a focused phone-only control before matchMedia notifies the hook.
    if (blur) act(() => focused.blur());
    happyDOM.setViewport({ width: 1280 });
    await container.querySelector("prism3d-frame")?.updateComplete;
    expect(screen.getByRole("button", { name: "Menu" }).getAttribute("aria-expanded")).toBe("false");
    const expected = name === "Library" ? focused : screen.getByRole("button", { name: "Collapse sidebar" });
    expect(document.activeElement === expected).toBe(true);
  } finally {
    happyDOM.setViewport({ width: innerWidth });
  }
});
