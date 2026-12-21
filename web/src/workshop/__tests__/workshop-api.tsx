import userEvent from "@testing-library/user-event";
import { render, screen } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { WorkshopScreen } from "../screen";
import { genericModel as generic, printer, u1Model } from "./fixtures";

/** A workshop API with these printers and the U1 and generic models. */
export function workshop(printers = [printer({ name: "U1", has_token: true })]) {
  return fakeApi({
    "GET /api/printers": { body: printers },
    "GET /api/printer-models": { body: [u1Model, generic] },
  });
}

export async function openAdd() {
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Add printer" }));
  return user;
}
