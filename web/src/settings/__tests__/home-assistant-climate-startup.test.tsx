import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Settings } from "../settings";
import { climatePath, connectionPath, homeAssistantApi, token, url } from "./home-assistant-fixtures";

test("saving the first connection recovers an empty climate list after a brief service failure", async () => {
  const api = homeAssistantApi();
  api.route(`PUT ${connectionPath}`, { body: { url, token_saved: true } });
  api.route(`GET ${climatePath}`, () => {
    api.route(`GET ${climatePath}`, { body: { bindings: [] } });
    return { status: 503 };
  });

  const user = userEvent.setup();
  render(<Settings />);
  await user.click(await screen.findByRole("button", { name: "Connect Home Assistant" }));
  await user.type(screen.getByLabelText("Home Assistant URL"), url);
  await user.type(screen.getByLabelText("Access token"), token);
  await user.click(screen.getByRole("button", { name: "Save connection" }));

  expect(await screen.findByText("No climate sensors linked.")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});
