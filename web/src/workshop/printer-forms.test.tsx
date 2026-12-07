import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { description } from "../test/a11y";
import { AddPrinter } from "./add-printer";
import { EditPrinter } from "./edit-printer";
import { printer, u1Model } from "./fixtures";
import { notices } from "./requests";

const noop = () => {};

/** What the rendered form would post. */
function posted() {
  const form = screen.getByRole("button", { name: /Save changes|Connect/ }).closest("form") as HTMLFormElement;
  return Object.fromEntries(new FormData(form));
}

describe("the add printer form", () => {
  test("says when the model list could not be loaded, but not while it loads", () => {
    const { rerender } = render(<AddPrinter models={null} notice={null} onCancel={noop} onSubmit={noop} />);
    expect(screen.queryByText(notices.noModels)).toBeNull();
    rerender(<AddPrinter models={[]} notice={null} onCancel={noop} onSubmit={noop} />);
    expect(screen.getByText(notices.noModels)).toBeTruthy();
  });

  test("cannot be submitted twice while the printer is being checked", () => {
    render(<AddPrinter models={[u1Model]} notice={null} busy onCancel={noop} onSubmit={noop} />);
    expect((screen.getByRole("button", { name: "Checking the printer…" }) as HTMLButtonElement).disabled).toBe(true);
  });

  test("announces a notice and describes the API key field", () => {
    render(<AddPrinter models={[u1Model]} notice={notices.keyRefused} onCancel={noop} onSubmit={noop} />);
    expect(screen.getByRole("alert").textContent).toBe(notices.keyRefused);
    const key = screen.getByLabelText("API key (optional)");
    expect((key as HTMLInputElement).type).toBe("password");
    expect(description(key)).toBe("Only when Moonraker authorization is turned on.");
  });
});

describe("the edit printer form", () => {
  function edit(overrides = {}, models = [u1Model]) {
    render(<EditPrinter printer={printer(overrides)} models={models} notice={null} onCancel={noop} onSubmit={noop} />);
  }

  test("starts from the printer's name, address, and model", () => {
    edit({ name: "U1", address: "http://192.168.19.60:7125" });
    expect(screen.getByRole("heading", { name: "Edit printer" })).toBeTruthy();
    expect(posted()).toMatchObject({ name: "U1", address: "http://192.168.19.60:7125", model: "snapmaker-u1" });
  });

  test("keeps a saved key unless it is forgotten, and can take that back", async () => {
    const user = userEvent.setup();
    edit({ has_token: true });
    const key = screen.getByLabelText("API key (optional)");
    expect(key.getAttribute("placeholder")).toBe("A key is saved");
    expect(description(key)).toBe("Leave empty to keep the saved key, or enter a new one.");
    expect(posted().forget_token).toBeUndefined();
    await user.click(screen.getByRole("button", { name: "Forget the saved key" }));
    expect(posted().forget_token).toBe("1");
    await user.click(screen.getByRole("button", { name: "Keep it" }));
    expect(posted().forget_token).toBeUndefined();
  });

  test("offers no forget link when no key is saved", () => {
    edit({ has_token: false });
    expect(screen.queryByRole("button", { name: "Forget the saved key" })).toBeNull();
    expect(screen.getByLabelText("API key (optional)").getAttribute("placeholder")).toBe("");
  });

  test("still posts the printer's model when the model list could not be loaded", () => {
    edit({}, []);
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(posted().model).toBe("snapmaker-u1");
  });
});
