import type { FormEvent } from "react";
import { Banner, Button, Field, PageHeader } from "./ui";

export function AddPrinter({
  failed,
  onCancel,
  onSubmit,
}: {
  failed: boolean;
  onCancel: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <section className="add">
      <PageHeader
        title="Add printer"
        detail="Connect a Moonraker printer. It is saved only if the printer accepts the address and token."
      />
      <form onSubmit={onSubmit}>
        <Field label="Name" name="name" required placeholder="U1" />
        <Field label="Address" name="address" required placeholder="printer.local" />
        <Field label="Token" name="token" required type="password" autoComplete="off" />
        {failed ? <Banner>The printer could not be reached. Nothing was saved.</Banner> : null}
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
