import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { settingsPath } from "../../../projects/__tests__/fixtures";
import { ProjectsSettings } from "../section";

test("an installation without community integrations explains the fallback without asking for credentials", async () => {
  fakeApi({
    [`GET ${settingsPath}`]: { body: { providers: [], credentials_available: false, communities: [] } },
  });
  render(<ProjectsSettings />);
  const accounts = within(await screen.findByRole("region", { name: "Community accounts" }));
  expect(accounts.getByText("Your profile")).toBeTruthy();
  expect(accounts.getByText("Bambu Cloud (MakerWorld)")).toBeTruthy();
  expect(accounts.getByText("Printables (Prusa account)")).toBeTruthy();
  expect(accounts.getByText("Thingiverse")).toBeTruthy();
  expect(accounts.getByText("MyMiniFactory")).toBeTruthy();
  expect(accounts.getByText(/without an account/i)).toBeTruthy();
  expect(accounts.queryByRole("button", { name: /connect/i })).toBeNull();
  expect(accounts.queryByLabelText(/password|api key|token/i)).toBeNull();
});
