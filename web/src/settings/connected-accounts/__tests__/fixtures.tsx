import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { homeAssistantApi } from "../../__tests__/home-assistant-fixtures";
import { Settings } from "../../settings";

export const path = "/api/connected-accounts/prusa";
export const read = `GET ${path}`;
export const home = {
  name: "Home Prusa",
  id: "086a69db-b55c-4337-b68c-4896f545c3cb",
  revision: "beaa5597-c000-473c-b808-37a1e13d67ea",
  status: "connected",
  checked_at: "2025-01-01T12:00:00Z",
  prusa_connect_verified: false,
  printables_verified: false,
};
export const garage = {
  ...home,
  name: "Garage Prusa",
  id: "b67bd139-357b-42c5-bd71-28b4a40f8840",
  revision: "91a2d5d7-aac8-4d83-8f3f-dd177b176879",
};
export const saved = { enabled: true, connections: [home, garage] };
export const target = { id: garage.id, revision: garage.revision };
export const authorize = "https://mcp.prusa3d.com/authorize?response_type=code&scope=basic_info+openid&state=a%2Fb";
export const callback = `?category=general&prusa=connected&prusa_id=${garage.id}#connected-accounts`;

export function open(
  reply: { status?: number; body?: unknown } = { body: saved },
  location = "?category=general#connected-accounts",
) {
  window.history.replaceState(null, "", `/settings${location}`);
  const api = homeAssistantApi();
  api.route(read, reply);
  const user = userEvent.setup();
  function show() {
    return render(
      <StrictMode>
        <Settings />
      </StrictMode>,
    );
  }
  async function manage(name = garage.name) {
    const row = within(await screen.findByRole("group", { name }));
    await user.click(row.getByRole("button", { name: "Manage" }));
    return within(await screen.findByRole("dialog", { name }));
  }
  return { api, user, show, manage };
}
