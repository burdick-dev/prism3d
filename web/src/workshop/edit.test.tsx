import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { AddPrinter } from "./add-printer";
import { CardMenu } from "./card-menu";
import { EditPrinter } from "./edit-printer";
import { printer, u1Model } from "./fixtures";
import { PrinterCard } from "./printer-card";
import { RemoveDialog } from "./remove-dialog";
import { notices, removedOutcome, savedOutcome } from "./requests";

const noop = () => {};

describe("card menu", () => {
  test("a card offers its actions only when the screen can act on them", () => {
    expect(renderToStaticMarkup(<PrinterCard printer={printer()} />)).not.toContain("Actions for");
    const html = renderToStaticMarkup(<PrinterCard printer={printer()} onEdit={noop} onRemove={noop} />);
    expect(html).toContain('aria-label="Actions for U1"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain('role="menu"');
  });

  test("the open menu is a disclosure of two buttons, not an ARIA menu", () => {
    const html = renderToStaticMarkup(<CardMenu name="U1" defaultOpen onEdit={noop} onRemove={noop} />);
    expect(html).toContain('aria-expanded="true"');
    expect(html).not.toContain('role="menu');
    expect(html).toContain(">Edit printer</button>");
    expect(html).toContain(">Remove printer</button>");
  });
});

describe("edit printer", () => {
  test("fills in the printer and keeps a saved key without showing it", () => {
    const html = renderToStaticMarkup(
      <EditPrinter
        printer={printer({ name: "U1", address: "http://192.168.19.60:7125", has_token: true })}
        models={[u1Model]}
        notice={null}
        onCancel={noop}
        onSubmit={noop}
      />,
    );
    expect(html).toContain("Edit printer");
    expect(html).toContain('value="U1"');
    expect(html).toContain('value="http://192.168.19.60:7125"');
    expect(html).toContain('name="model" value="snapmaker-u1"');
    expect(html).toContain('placeholder="A key is saved"');
    expect(html).toContain("Forget the saved key");
    expect(html).not.toContain('name="forget_token"');
    expect(html).toContain("Save changes");
  });

  test("offers no forget link when no key is saved, and still posts the model without a model list", () => {
    const html = renderToStaticMarkup(
      <EditPrinter printer={printer()} models={[]} notice={null} onCancel={noop} onSubmit={noop} />,
    );
    expect(html).not.toContain("Forget the saved key");
    expect(html).not.toContain("A key is saved");
    expect(html).toContain('type="hidden" name="model" value="snapmaker-u1"');
  });
});

describe("remove printer", () => {
  test("asks before removing and names the printer", () => {
    const html = renderToStaticMarkup(
      <RemoveDialog printer={printer({ name: "Bench" })} notice={null} onCancel={noop} onConfirm={noop} />,
    );
    expect(html).toContain('role="alertdialog"');
    expect(html).toContain("Remove Bench?");
    expect(html).toContain("Nothing on the printer changes");
    expect(html).toContain("Remove printer");
  });
});

describe("add printer", () => {
  test("says when the model list could not be loaded, and says nothing while it loads", () => {
    const failed = renderToStaticMarkup(<AddPrinter models={[]} notice={null} onCancel={noop} onSubmit={noop} />);
    expect(failed).toContain(notices.noModels);
    const loading = renderToStaticMarkup(<AddPrinter models={null} notice={null} onCancel={noop} onSubmit={noop} />);
    expect(loading).not.toContain(notices.noModels);
  });

  test("cannot be submitted twice while the printer is being checked", () => {
    const html = renderToStaticMarkup(
      <AddPrinter models={[u1Model]} notice={null} busy onCancel={noop} onSubmit={noop} />,
    );
    expect(html).toMatch(/<button type="submit" disabled="">Checking the printer…<\/button>/);
  });

  test("a notice is announced", () => {
    const html = renderToStaticMarkup(
      <AddPrinter models={[u1Model]} notice={notices.keyRefused} onCancel={noop} onSubmit={noop} />,
    );
    expect(html).toContain(`<p class="banner" role="alert">${notices.keyRefused}</p>`);
  });
});

describe("request outcomes", () => {
  test("a refused save says why and keeps the form open", () => {
    expect(savedOutcome(204, undefined)).toEqual({ ok: true });
    expect(savedOutcome(422, "token")).toEqual({ ok: false, notice: notices.needsKey });
    expect(savedOutcome(422, "token_refused")).toEqual({ ok: false, notice: notices.keyRefused });
    expect(savedOutcome(401, undefined)).toEqual({ ok: false, notice: notices.signedOut });
    expect(savedOutcome(422, "unreachable")).toEqual({ ok: false, notice: notices.unreachable });
    expect(savedOutcome(422, undefined)).toEqual({ ok: false, notice: notices.unreachable });
    expect(savedOutcome(422, "model")).toEqual({ ok: false, notice: notices.invalid });
    expect(savedOutcome(404, undefined)).toMatchObject({ ok: false, gone: true });
    expect(savedOutcome(500, undefined)).toEqual({ ok: false, notice: notices.failed });
  });

  test("a printer with history is kept, and one already gone counts as removed", () => {
    expect(removedOutcome(204, undefined, "U1")).toEqual({ ok: true });
    expect(removedOutcome(404, undefined, "U1")).toEqual({ ok: true });
    expect(removedOutcome(409, "history", "U1")).toEqual({ ok: false, notice: notices.history("U1") });
    expect(removedOutcome(500, undefined, "U1")).toEqual({ ok: false, notice: notices.failed });
    expect(removedOutcome(401, undefined, "U1")).toEqual({ ok: false, notice: notices.signedOut });
  });
});
