import { describe, expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { description } from "../../../__tests__/a11y";
import { coreOneModel, printer, u1Model } from "../../__tests__/fixtures";
import { notices } from "../../data/requests";
import { AddPrinter } from "../add-printer";
import { EditPrinter } from "../edit-printer";

const noop = () => {};

/** What the rendered form would post. */
function posted() {
  const form = screen.getByRole("button", { name: /Save changes|Connect/ }).closest("form") as HTMLFormElement;
  return Object.fromEntries(new FormData(form));
}

test.each(["Add", "Edit"])("%s goes from Printer name to Location to Address when tabbing", async (mode) => {
  const user = userEvent.setup();
  const props = { models: [u1Model], notice: null, onCancel: noop, onSubmit: noop };
  render(mode === "Add" ? <AddPrinter {...props} /> : <EditPrinter {...props} printer={printer()} />);
  await user.click(screen.getByRole("textbox", { name: "Printer name" }));
  await user.tab();
  const location = screen.getByRole("textbox", { name: /Location/ });
  expect(document.activeElement).toBe(location);
  expect(document.getElementById(location.getAttribute("aria-describedby") ?? "")?.isConnected).toBe(true);
  await user.tab();
  expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Address" }));
});

describe("the add printer form", () => {
  test("Moonraker defaults to Automatic and only asks for a URL in Custom", async () => {
    const user = userEvent.setup();
    render(<AddPrinter models={[u1Model]} notice={null} onCancel={noop} onSubmit={noop} />);
    expect(posted()["camera_source"]).toBe("automatic");
    expect(screen.queryByRole("radio", { name: "A specific camera" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Show preview" })).toBeNull();
    await user.click(screen.getByRole("radio", { name: "Custom URL" }));
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: /Camera URL/ }).required).toBe(true);
    await user.click(screen.getByRole("radio", { name: "Disabled" }));
    expect(posted()["camera_source"]).toBe("disabled");
    expect(posted()["camera"]).toBeUndefined();
  });

  test("accepts at most 80 characters in Location", async () => {
    const user = userEvent.setup();
    render(<AddPrinter models={[u1Model]} notice={null} onCancel={noop} onSubmit={noop} />);
    const location = screen.getByRole<HTMLInputElement>("textbox", { name: /Location/ });
    const atLimit = "A".repeat(80);
    await user.type(location, `${atLimit}B`);
    expect(location.value).toBe(atLimit);
  });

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

describe("the printer type decides the fields and the models", () => {
  test("offers local types with models, Klipper / Moonraker first, then the cloud option", async () => {
    const user = userEvent.setup();
    render(<AddPrinter models={[u1Model, coreOneModel]} notice={null} onCancel={noop} onSubmit={noop} />);
    await user.click(screen.getByRole("combobox", { name: "Printer type" }));
    expect(screen.getAllByRole("option").map((option) => option.querySelector("strong")?.textContent)).toEqual([
      "Klipper / Moonraker",
      "Prusa",
      "Prusa Connect",
    ]);
  });

  test("choosing Prusa requires its PrusaLink API key and offers only Prusa models", async () => {
    const user = userEvent.setup();
    render(<AddPrinter models={[u1Model, coreOneModel]} notice={null} onCancel={noop} onSubmit={noop} />);
    expect((screen.getByLabelText("API key (optional)") as HTMLInputElement).required).toBe(false);
    expect(description(screen.getByLabelText("Address"))).toBe(
      "Moonraker's address; port 7125 is assumed when left out.",
    );
    await user.click(screen.getByRole("combobox", { name: "Printer type" }));
    await user.click(screen.getByRole("option", { name: /PrusaLink/ }));
    const key = screen.getByLabelText("API key") as HTMLInputElement;
    expect(key.required).toBe(true);
    expect(description(key)).toBe("The PrusaLink API key shown in the printer's network settings.");
    expect(screen.getByLabelText("Printer name").getAttribute("placeholder")).toBe("e.g. Core One L");
    await user.click(screen.getByRole("combobox", { name: "Model" }));
    const models = within(screen.getByRole("listbox", { name: "Model" }));
    expect(models.getAllByRole("option")).toHaveLength(1);
    expect(models.getByRole("option", { name: /Prusa CORE One/ })).toBeTruthy();
  });

  test("editing shows the type but does not let it change", () => {
    render(
      <EditPrinter
        printer={printer({ model: coreOneModel })}
        models={[coreOneModel]}
        notice={null}
        onCancel={noop}
        onSubmit={noop}
      />,
    );
    expect(screen.getByText("Prusa")).toBeTruthy();
    expect(screen.getByText(/The type cannot change/)).toBeTruthy();
    expect(screen.queryByRole("combobox", { name: "Printer type" })).toBeNull();
  });

  test("editing a Prusa explains when its key can be kept and lets the user forget it", async () => {
    const user = userEvent.setup();
    render(
      <EditPrinter
        printer={printer({ model: coreOneModel, has_token: true })}
        models={[coreOneModel]}
        notice={null}
        onCancel={noop}
        onSubmit={noop}
      />,
    );
    const key = screen.getByLabelText("API key");
    expect(key.getAttribute("placeholder")).toBe("A key is saved");
    expect(description(key)).toContain(
      "If the address changes, enter the PrusaLink API key again or forget the saved key.",
    );
    expect(posted()["forget_token"]).toBeUndefined();
    await user.click(screen.getByRole("button", { name: "Forget the saved key" }));
    expect(posted()["forget_token"]).toBe("1");
    expect(key.getAttribute("placeholder")).toBe("");
    await user.click(screen.getByRole("button", { name: "Keep it" }));
    expect(posted()["forget_token"]).toBeUndefined();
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
    expect(posted()["forget_token"]).toBeUndefined();
    await user.click(screen.getByRole("button", { name: "Forget the saved key" }));
    expect(posted()["forget_token"]).toBe("1");
    await user.click(screen.getByRole("button", { name: "Keep it" }));
    expect(posted()["forget_token"]).toBeUndefined();
  });

  test("offers no forget link when no key is saved", () => {
    edit({ has_token: false });
    expect(screen.queryByRole("button", { name: "Forget the saved key" })).toBeNull();
    expect(screen.getByLabelText("API key (optional)").getAttribute("placeholder")).toBe("");
  });

  test("still posts the printer's model when the model list could not be loaded", () => {
    edit({}, []);
    expect(screen.queryByRole("combobox", { name: "Model" })).toBeNull();
    expect(posted()["model"]).toBe("snapmaker-u1");
  });
});
