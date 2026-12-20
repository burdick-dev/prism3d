import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen } from "../../__tests__/as-admin";
import { Settings } from "../settings";
import { climatePath, connectionPath, homeAssistantApi, revision, token, url } from "./home-assistant-fixtures";

test("saving the first connection recovers an empty climate list after a brief service failure", async () => {
  const api = homeAssistantApi();
  api.route(`PUT ${connectionPath}`, () => {
    api.route(`GET ${climatePath}`, () => {
      api.route(`GET ${climatePath}`, { body: { bindings: [] } });
      return { status: 503 };
    });
    return { body: { url, token_saved: true, revision } };
  });

  const user = userEvent.setup();
  render(<Settings />);
  await user.type(await screen.findByLabelText("Home Assistant URL"), url);
  await user.type(screen.getByLabelText("Access token"), token);
  await user.click(screen.getByRole("button", { name: "Test and save" }));

  expect(await screen.findByText("No climate sensors linked.")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});
