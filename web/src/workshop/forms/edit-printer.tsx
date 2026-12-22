import { type FormEvent, useRef, useState } from "react";
import "./forms.css";
import { Banner, Button, Field, PageHeader } from "../../ui";
import type { PrinterDraft } from "../data/bambu-setup";
import type { Printer, PrinterModel } from "../data/printers";
import { noticeName, printerDraft } from "../data/requests";
import { BambuEditControls } from "./bambu-edit-controls";
import { AllowBambuControls, BambuResult, CheckingBambu } from "./bambu-panels";
import { LocalCamera } from "./camera-field";
import { LocationField } from "./location-field";
import { ModelPicker } from "./model-picker";
import { MoonrakerCamera } from "./moonraker-camera";
import { savedKey, typeOf } from "./printer-types";
import { useBambuEdit } from "./use-bambu-edit";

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
  onSubmit: (draft: PrinterDraft, onRefused?: () => void) => void;
}) {
  const form = useRef<HTMLFormElement>(null);
  const bambu = useBambuEdit(printer);
  const isBambu = printer.model.protocol === "bambu";
  const type = typeOf(printer.model.protocol);
  const { step } = bambu;

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const draft = isBambu ? bambu.saveDraft(event.currentTarget) : printerDraft(event.currentTarget);
    onSubmit(draft, draft["bambu_controls"] ? bambu.refused : undefined);
  }

  function recheck() {
    if (form.current?.reportValidity()) void bambu.recheck(printerDraft(form.current));
  }

  return (
    <>
      <section className="add" hidden={step.kind !== "fields" || bambu.manual}>
        <PageHeader
          title="Edit printer"
          detail={`Change how Prism3D reaches ${printer.name}. A new ${type?.tested ?? "address or API key"} is tested before it is saved.`}
        />
        <form ref={form} onSubmit={save} onChange={isBambu ? bambu.change : undefined}>
          <EditFields printer={printer} models={models} />
          {isBambu && (
            <BambuEditControls
              mode={bambu.observed}
              controls={bambu.status}
              staged={bambu.staged}
              busy={busy}
              onCheck={recheck}
              onManual={() => bambu.setManual(true)}
              onMonitor={() => bambu.choose("monitoring_only")}
            />
          )}
          {bambu.notice || notice ? (
            <Banner code={noticeName(bambu.notice ?? notice)}>{bambu.notice ?? notice}</Banner>
          ) : null}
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
      {step.kind === "checking" && <CheckingBambu onCancel={bambu.dismiss} />}
      {bambu.manual ? (
        <AllowBambuControls
          editing
          busy={busy}
          onBack={() => bambu.setManual(false)}
          onConfirm={() => bambu.choose("manual")}
        />
      ) : step.kind === "result" ? (
        <BambuResult
          editing
          mode={step.mode}
          busy={busy}
          onCancel={bambu.dismiss}
          onRetry={() => void bambu.recheck(step.draft)}
          onManual={() => bambu.setManual(true)}
          onChoose={bambu.choose}
        />
      ) : null}
    </>
  );
}

function EditFields({ printer, models }: { printer: Printer; models: PrinterModel[] | null }) {
  const [forget, setForget] = useState(false);
  const keySaved = printer.has_token && !forget;
  const type = typeOf(printer.model.protocol);
  const key = type?.key ?? { label: "API key (optional)", required: false, hint: "" };
  const saved = key.saved ?? savedKey;
  const isPrusaLink = printer.model.protocol === "prusalink";
  const savedHint = isPrusaLink
    ? "Leave empty to keep the key at this address. If the address changes, enter the PrusaLink API key again or forget the saved key."
    : saved.hint;
  return (
    <>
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
        hint={keySaved ? savedHint : key.hint}
      />
      {printer.has_token && (!key.required || isPrusaLink) ? <ForgetKey forget={forget} onChange={setForget} /> : null}
      <LocalCamera protocol={printer.model.protocol} printer={printer} />
      {models?.length ? (
        <ModelPicker models={models} initial={printer.model.id} />
      ) : (
        <input type="hidden" name="model" value={printer.model.id} />
      )}
      {printer.model.protocol === "moonraker" && <MoonrakerCamera printer={printer} />}
    </>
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
