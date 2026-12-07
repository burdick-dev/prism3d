import type { FormEvent } from "react";
import { Banner, Button, Field, PageHeader } from "../ui";
import { ModelPicker } from "./model-picker";
import type { PrinterModel } from "./printers";
import { notices } from "./requests";

export function AddPrinter({
  models,
  notice,
  busy = false,
  onCancel,
  onSubmit,
}: {
  /** `null` while loading; empty when the list could not be read. */
  models: PrinterModel[] | null;
  notice: string | null;
  busy?: boolean;
  onCancel: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <section className="add">
      <PageHeader
        title="Add printer"
        detail="Connect a Moonraker printer. It is saved only if the printer accepts the address."
      />
      <form onSubmit={onSubmit}>
        {models?.length ? <ModelPicker models={models} /> : null}
        {models?.length === 0 ? <p className="hint">{notices.noModels}</p> : null}
        <Field label="Printer name" name="name" required placeholder="U1" />
        <Field label="Address" name="address" required placeholder="printer.local" />
        <Field
          label="API key (optional)"
          name="token"
          type="password"
          autoComplete="off"
          hint="Only when Moonraker authorization is turned on."
        />
        {notice ? <Banner>{notice}</Banner> : null}
        <div className="actions">
          <Button type="button" variant="secondary" onClick={onCancel}>
            Cancel
          </Button>
          <Button type="submit" disabled={busy}>
            {busy ? "Checking the printer…" : "Connect"}
          </Button>
        </div>
      </form>
    </section>
  );
}
