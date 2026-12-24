import { expect, test } from "bun:test";
import { screen } from "@testing-library/dom";
import { fakeApi } from "./fake-api";

test("Workshop login opens outside the shell and keeps the provider's return destination", async () => {
  window.history.replaceState(null, "", "/login?stay&next=%2Fsettings%3Fcategory%3Dprojects%23connected-accounts");
  const api = fakeApi({
    "GET /api/sign-in": { body: { passkeys: true, providers: [{ id: "fixture", name: "Fixture" }], setup: false } },
  });
  const root = document.createElement("div");
  root.id = "root";
  document.body.append(root);
  try {
    // Execute the same entry that the Workshop document loads, not the React App component.
    await import("../entry");
    await screen.findByRole("button", { name: "Sign in with a passkey" });
    const provider = screen.getByRole("link", { name: "Continue with Fixture" });
    expect(provider.getAttribute("href")).toBe(
      "/login/start?provider=fixture&next=%2Fsettings%3Fcategory%3Dprojects%23connected-accounts",
    );
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(api.sent("GET", "/api/session/permissions")).toEqual([]);
  } finally {
    root.remove();
  }
});
