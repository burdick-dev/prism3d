import type { FormEvent } from "react";
import { Banner, Button, Field, PageHeader } from "../ui";

export function AddPrinter({
  notice,
  onCancel,
  onSubmit,
}: {
  notice: string | null;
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
