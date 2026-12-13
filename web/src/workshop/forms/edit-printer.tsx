import { type FormEvent, useState } from "react";
import "./forms.css";
import { Banner, Button, Field, PageHeader } from "../../ui";
import type { Printer, PrinterModel } from "../data/printers";
import { CameraField } from "./camera-field";
import { LocationField } from "./location-field";
import { ModelPicker } from "./model-picker";
import { savedKey, typeOf } from "./printer-types";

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
  const type = typeOf(printer.model.protocol);
  const key = type?.key ?? { label: "API key (optional)", required: false, hint: "" };
  const saved = key.saved ?? savedKey;
  return (
    <section className="add">
      <PageHeader
        title="Edit printer"
        detail={`Change how Prism3D reaches ${printer.name}. A new ${type?.tested ?? "address or API key"} is tested before it is saved.`}
      />
      <form onSubmit={onSubmit}>
        <div className="fixed-type">
          <span>Printer type</span>
          <strong>{type?.name ?? printer.model.protocol}</strong>
          <span className="hint">The type cannot change. Remove the printer and add it again to change it.</span>
        </div>
        <Field label="Printer name" name="name" required defaultValue={printer.name} />
        <LocationField saved={printer.location} />
        <Field label="Address" name="address" required defaultValue={printer.address} hint={type?.address.hint} />
        {type?.serial ? (
          <Field
            label={type.serial.label}
            name="serial"
            required
            autoComplete="off"
            defaultValue={printer.serial ?? ""}
            hint={type.serial.hint}
          />
        ) : null}
        <Field
          label={key.label}
          name="token"
          type="password"
          autoComplete="off"
          placeholder={keySaved ? saved.placeholder : ""}
          hint={keySaved ? saved.hint : key.hint}
        />
        {/* A printer that requires its key cannot work without one, so it is not offered. */}
        {printer.has_token && !key.required ? <ForgetKey forget={forget} onChange={setForget} /> : null}
        {/* Bambu cameras speak their own protocol, which Prism3D does not read yet. */}
        {printer.model.protocol === "bambu" ? null : <CameraField saved={printer.camera} />}
        {models?.length ? (
          <ModelPicker models={models} initial={printer.model.id} />
        ) : (
          <input type="hidden" name="model" value={printer.model.id} />
        )}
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

/** Marks the saved key to be forgotten on save, and takes that back. */
function ForgetKey({ forget, onChange }: { forget: boolean; onChange: (forget: boolean) => void }) {
  if (!forget) {
    return (
      <button type="button" className="link danger" onClick={() => onChange(true)}>
        Forget the saved key
      </button>
    );
  }
  return (
    <p className="forget">
      <input type="hidden" name="forget_token" value="1" />
      The saved key will be forgotten when you save.{" "}
      <button type="button" className="link" onClick={() => onChange(false)}>
        Keep it
      </button>
    </p>
  );
}
