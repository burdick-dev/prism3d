import { type FormEvent, useState } from "react";
import { Picker } from "../../picker";
import { Banner, Button, Field, PageHeader } from "../../ui";
import type { PrinterModel } from "../data/printers";
import { notices } from "../data/requests";
import { LocationField } from "./location-field";
import { ModelPicker } from "./model-picker";
import { availableTypes } from "./printer-types";

/** Printer type first, then how to reach the printer, then its model, as in Figma frames 13 to 16. */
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
  const types = availableTypes(models ?? []);
  const [chosen, setChosen] = useState<string | null>(null);
  const type = types.find((candidate) => candidate.protocol === chosen) ?? types[0];
  const typeModels = (models ?? []).filter((model) => model.protocol === type?.protocol);
  return (
    <section className="add">
      <PageHeader
        title="Add printer"
        detail="Choose the printer type, then how Prism3D reaches it. It is saved only if the printer answers."
      />
      <form onSubmit={onSubmit}>
        {type ? (
          <Picker
            label="Printer type"
            value={type.protocol}
            onChange={setChosen}
            items={types.map((each) => ({ id: each.protocol, title: each.name, detail: each.description }))}
          />
        ) : null}
        {models?.length === 0 ? <p className="hint">{notices.noModels}</p> : null}
        <Field label="Printer name" name="name" required placeholder={type?.namePlaceholder ?? "e.g. U1"} />
        <LocationField />
        <Field
          label="Address"
          name="address"
          required
          placeholder={type?.address.placeholder ?? "printer.local"}
          hint={type?.address.hint}
        />
        {type?.serial ? (
          <Field
            label={type.serial.label}
            name="serial"
            required
            autoComplete="off"
            placeholder={type.serial.placeholder}
            hint={type.serial.hint}
          />
        ) : null}
        <Field
          label={type?.key.label ?? "API key (optional)"}
          name="token"
          type="password"
          autoComplete="off"
          required={type?.key.required}
          placeholder={type?.key.placeholder}
          hint={type?.key.hint}
        />
        {typeModels.length ? <ModelPicker key={type?.protocol} models={typeModels} /> : null}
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
