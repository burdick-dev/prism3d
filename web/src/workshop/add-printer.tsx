import type { FormEvent } from "react";
import { Banner, Button, Field, PageHeader } from "../ui";
import { ModelPicker } from "./model-picker";
import type { PrinterModel } from "./printers";

export function AddPrinter({
  models,
  notice,
  onCancel,
  onSubmit,
}: {
  models: PrinterModel[];
  notice: string | null;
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
        <ModelPicker models={models} />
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
          <Button type="submit">Connect</Button>
        </div>
      </form>
    </section>
  );
}
