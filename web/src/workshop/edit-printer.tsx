import { useState, type FormEvent } from "react";
import { Banner, Button, Field, PageHeader } from "../ui";
import { ModelPicker } from "./model-picker";
import type { Printer, PrinterModel } from "./printers";

export function EditPrinter({
  printer,
  models,
  notice,
  onCancel,
  onSubmit,
}: {
  printer: Printer;
  models: PrinterModel[];
  notice: string | null;
  onCancel: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  const [forget, setForget] = useState(false);
  const keySaved = printer.has_token && !forget;
  return (
    <section className="add">
      <PageHeader
        title="Edit printer"
        detail={`Change how Prism3D reaches ${printer.name}. A new address or API key is tested before it is saved.`}
      />
      <form onSubmit={onSubmit}>
        {models.length ? (
          <ModelPicker models={models} initial={printer.model.id} />
        ) : (
          <input type="hidden" name="model" value={printer.model.id} />
        )}
        <Field label="Printer name" name="name" required defaultValue={printer.name} />
        <Field label="Address" name="address" required defaultValue={printer.address} />
        <Field
          label="API key (optional)"
          name="token"
          type="password"
          autoComplete="off"
          placeholder={keySaved ? "A key is saved" : ""}
          hint={
            keySaved
              ? "Leave empty to keep the saved key, or enter a new one."
              : "Only when Moonraker authorization is turned on."
          }
        />
        {printer.has_token ? (
          forget ? (
            <p className="forget">
              <input type="hidden" name="forget_token" value="1" />
              The saved key will be forgotten when you save.{" "}
              <button type="button" className="link" onClick={() => setForget(false)}>
                Keep it
              </button>
            </p>
          ) : (
            <button type="button" className="link danger" onClick={() => setForget(true)}>
              Forget the saved key
            </button>
          )
        ) : null}
        {notice ? <Banner>{notice}</Banner> : null}
        <div className="actions">
          <Button type="button" variant="secondary" onClick={onCancel}>
            Cancel
          </Button>
          <Button type="submit">Save changes</Button>
        </div>
      </form>
    </section>
  );
}
