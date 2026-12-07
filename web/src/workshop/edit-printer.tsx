import { type FormEvent, useState } from "react";
import { Banner, Button, Field, PageHeader } from "../ui";
import { ModelPicker } from "./model-picker";
import { keyField, type Printer, type PrinterModel } from "./printers";

export function EditPrinter({
  printer,
  models,
  notice,
  busy = false,
  onCancel,
  onSubmit,
}: {
  printer: Printer;
  /** `null` while loading; empty when the list could not be read. */
  models: PrinterModel[] | null;
  notice: string | null;
  busy?: boolean;
  onCancel: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  const [forget, setForget] = useState(false);
  const keySaved = printer.has_token && !forget;
  const key = keyField(printer.model.protocol);
  return (
    <section className="add">
      <PageHeader
        title="Edit printer"
        detail={`Change how Prism3D reaches ${printer.name}. A new address or API key is tested before it is saved.`}
      />
      <form onSubmit={onSubmit}>
        {models?.length ? (
          <ModelPicker models={models} initial={printer.model.id} />
        ) : (
          <input type="hidden" name="model" value={printer.model.id} />
        )}
        <Field label="Printer name" name="name" required defaultValue={printer.name} />
        <Field label="Address" name="address" required defaultValue={printer.address} />
        <Field
          label={key.label}
          name="token"
          type="password"
          autoComplete="off"
          placeholder={keySaved ? "A key is saved" : ""}
          hint={keySaved ? "Leave empty to keep the saved key, or enter a new one." : key.hint}
        />
        {/* A printer that requires its key cannot work without one, so it is not offered. */}
        {printer.has_token && !key.required ? (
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
          <Button type="submit" disabled={busy}>
            {busy ? "Checking the printer…" : "Save changes"}
          </Button>
        </div>
      </form>
    </section>
  );
}
