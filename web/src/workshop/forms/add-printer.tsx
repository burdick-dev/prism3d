import { type FormEvent, useState } from "react";
import { Picker } from "../../picker";
import { Banner, Button, Field, PageHeader } from "../../ui";
import type { PrinterDraft } from "../data/bambu-setup";
import type { BambuControls, PrinterModel } from "../data/printers";
import { noticeName, notices, printerDraft } from "../data/requests";
import { AddPrusa } from "./add-prusa";
import { AllowBambuControls, BambuResult, CheckingBambu } from "./bambu-panels";
import { LocalCamera } from "./camera-field";
import { LocationField } from "./location-field";
import { ModelPicker } from "./model-picker";
import { MoonrakerCamera } from "./moonraker-camera";
import { availableTypes, type PrinterType } from "./printer-types";
import { useBambuCheck } from "./use-bambu-check";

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
  onSubmit: (draft: PrinterDraft, onRefused?: () => void) => void;
}) {
  const types = availableTypes(models ?? []);
  const [chosen, setChosen] = useState<string | null>(null);
  const type = types.find((candidate) => candidate.protocol === chosen) ?? types[0];
  const typeModels = (models ?? []).filter((model) => model.protocol === type?.protocol);
  const bambu = useBambuCheck();
  const [manual, setManual] = useState(false);
  const { step } = bambu;
  if (chosen === "prusa-connect") return <AddPrusa onCancel={onCancel} />;

  function connect(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const draft = printerDraft(event.currentTarget);
    if (type?.protocol === "bambu") void bambu.check(draft);
    else onSubmit(draft);
  }

  function save(controls: BambuControls) {
    if (step.kind !== "result") return;
    onSubmit({ ...step.draft, bambu_controls: controls }, () => {
      setManual(false);
      bambu.dismiss();
    });
  }

  return (
    <>
      <section className="add" hidden={step.kind !== "fields"}>
        <PageHeader
          title="Add printer"
          detail="Choose the printer type, then how Prism3D reaches it. It is saved only if the printer answers."
        />
        <form onSubmit={connect}>
          <TypePicker
            loading={models === null}
            types={types}
            type={type}
            onChange={(value) => {
              if (busy) return;
              bambu.dismiss();
              setChosen(value);
            }}
          />
          <AddFields type={type} models={typeModels} />
          {bambu.notice || notice ? (
            <Banner code={noticeName(bambu.notice ?? notice)}>{bambu.notice ?? retryNotice(notice, type)}</Banner>
          ) : null}
          <div className="actions">
            <Button type="button" variant="secondary" onClick={onCancel}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy}>
              {connectLabel(busy, type)}
            </Button>
          </div>
        </form>
      </section>
      {step.kind === "checking" && <CheckingBambu onCancel={onCancel} />}
      {step.kind === "result" &&
        (manual ? (
          <AllowBambuControls busy={busy} onBack={() => setManual(false)} onConfirm={() => save("manual")} />
        ) : (
          <BambuResult
            mode={step.mode}
            busy={busy}
            onCancel={onCancel}
            onRetry={() => void bambu.check(step.draft)}
            onManual={() => setManual(true)}
            onChoose={save}
          />
        ))}
    </>
  );
}

function TypePicker({
  loading,
  types,
  type,
  onChange,
}: {
  loading: boolean;
  types: PrinterType[];
  type?: PrinterType | undefined;
  onChange: (value: string) => void;
}) {
  const local =
    types.length || loading
      ? types.map(({ protocol, name, description }) => ({ id: protocol, title: name, detail: description }))
      : [{ id: "local", title: "Local printer" }];
  const cloud = { id: "prusa-connect", title: "Prusa Connect", detail: "Through your own Prusa account" };
  return (
    <>
      <Picker label="Printer type" value={type?.protocol ?? "local"} onChange={onChange} items={[...local, cloud]} />
      {!loading && !types.length && <p className="hint">{notices.noModels}</p>}
    </>
  );
}

function connectLabel(busy: boolean, type: PrinterType | undefined) {
  if (busy) return "Checking the printer…";
  return type?.protocol === "bambu" ? "Check connection" : "Connect";
}

function retryNotice(notice: string | null, type: PrinterType | undefined) {
  if (notice && type?.protocol === "bambu") return `${notice} Check the connection again before saving.`;
  return notice;
}

function AddFields({ type, models }: { type: PrinterType | undefined; models: PrinterModel[] }) {
  return (
    <>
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
      <LocalCamera protocol={type?.protocol} />
      {models.length ? <ModelPicker key={type?.protocol} models={models} /> : null}
      {type?.protocol === "moonraker" && <MoonrakerCamera />}
    </>
  );
}
