import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { privateRequest } from "../../settings/connected-accounts/requests";
import { SettingsDialog } from "../../settings/settings-dialog";
import { Banner, Button, Field, Select } from "../../ui";
import { personalPrinter } from "../data/fleet-printer";
import type { PrinterModel } from "../data/printers";
import { locationMaxLength, notices } from "../data/requests";
import { useOneAtATime } from "../data/use-one-at-a-time";
import type { PrusaPrinter } from "../data/use-prusa-fleet";
import { typeOf } from "./printer-types";
import { type Problem, refusal } from "./prusalink-refusal";
import "./add-prusalink.css";

type Props = {
  printer: PrusaPrinter;
  models: PrinterModel[] | null;
  onCancel: () => void;
  onLinked: (id: string) => void;
};
type Details = { address: string; model: PrinterModel; name: string; location: string | null };
type Review = { kind: "review"; details: Details; token: string };
type Step = { kind: "edit"; details?: Details | undefined } | Review;

async function addLocal({ id, account_id, revision }: PrusaPrinter, review: Review, signal: AbortSignal) {
  const { address, model, name, location } = review.details;
  const local = { address, token: review.token, model: model.id, name, location };
  try {
    const response = await fetch("/api/printers/prusa-connect/add-local", {
      ...privateRequest,
      method: "POST",
      headers: { "Content-Type": "application/json" },
      signal: AbortSignal.any([signal, AbortSignal.timeout(30_000)]),
      body: JSON.stringify({ id, account_id, revision, ...local, share_with_workshop: true }),
    });
    const body = await response.json().catch(() => null);
    if (!response.ok) return { problem: refusal(response.status, body?.code ?? body?.error?.code) };
    const localId: unknown = body?.id;
    if ([200, 201].includes(response.status) && typeof localId === "string" && localId.trim()) return { id: localId };
  } catch {
    // A lost reply does not mean the printer was not added. Never retry automatically.
  }
  return { problem: { code: "lost", notice: notices.lost } };
}

export function AddPrusaLink(props: Props) {
  // A refreshed account or binding must never inherit another target’s credentials or consent.
  const { id, account_id, revision } = props.printer;
  return <ConnectionDialog key={JSON.stringify([id, account_id, revision])} {...props} />;
}

function ConnectionDialog({ printer, models, onCancel, onLinked }: Props) {
  const formId = useId();
  const [step, setStep] = useState<Step>({ kind: "edit" });
  const [problem, setProblem] = useState<Problem>();
  const [confirmed, setConfirmed] = useState(false);
  const { busy, run } = useOneAtATime();
  const pending = useRef<AbortController | null>(null);
  useEffect(() => () => pending.current?.abort(), []);
  const catalog = models?.filter((model) => model.protocol === "prusalink");
  const reviewing = step.kind === "review";

  function connect() {
    if (!reviewing || !confirmed) return;
    run(async () => {
      const controller = new AbortController();
      pending.current = controller;
      setProblem(undefined);
      const result = await addLocal(printer, step, controller.signal);
      if (controller.signal.aborted) return;
      if (result.id) return onLinked(result.id);
      setConfirmed(false);
      setProblem(result.problem);
    });
  }

  function back() {
    setProblem(undefined);
    setConfirmed(false);
    // Editing the address requires a fresh key.
    setStep({ kind: "edit", details: step.details });
  }

  return (
    <SettingsDialog
      className="add-prusalink"
      heading={reviewing ? "Share with the workshop?" : "Add PrusaLink"}
      busy={busy}
      onCancel={onCancel}
    >
      {reviewing ? (
        <>
          <SharingPreview {...step.details} />
          <label className="share-printer">
            <input
              type="checkbox"
              checked={confirmed}
              disabled={busy}
              onChange={(event) => setConfirmed(event.currentTarget.checked)}
            />
            Share this printer with the workshop
          </label>
          {problem && <Banner code={problem.code}>{problem.notice}</Banner>}
        </>
      ) : (
        <ConnectionFields formId={formId} printer={printer} catalog={catalog} initial={step.details} review={setStep} />
      )}
      <div className="actions">
        <Button type="button" variant="secondary" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        {reviewing ? (
          <>
            <Button type="button" variant="secondary" onClick={back} disabled={busy}>
              Back
            </Button>
            <Button type="button" onClick={connect} disabled={!confirmed || busy}>
              {busy ? "Connecting…" : "Connect and share"}
            </Button>
          </>
        ) : (
          <Button type="submit" form={formId} disabled={!catalog?.length}>
            Review sharing
          </Button>
        )}
      </div>
    </SettingsDialog>
  );
}

function ConnectionFields({
  formId,
  printer,
  catalog,
  initial,
  review,
}: {
  formId: string;
  printer: PrusaPrinter;
  catalog?: PrinterModel[] | undefined;
  initial?: Details | undefined;
  review: (step: Review) => void;
}) {
  const [notice, setNotice] = useState<string>();
  if (!catalog)
    return (
      <p role="status" data-state="loading">
        Loading PrusaLink models…
      </p>
    );
  if (!catalog.length)
    return <Banner code="models_unavailable">PrusaLink models are unavailable. Reload the page and try again.</Banner>;
  const match = initial?.model.id ?? personalPrinter(printer, catalog).model.id;
  const selected = catalog.find(({ id }) => id === match);
  const type = typeOf("prusalink");

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const read = (field: string) => String(form.get(field) ?? "").trim();
    const address = read("address");
    const token = read("token");
    const name = read("name");
    const model = catalog?.find(({ id }) => id === read("model"));
    if (!address || !token || !name || !model) {
      setNotice("Enter the address, API key and shared name, and choose a model.");
      return;
    }
    review({ kind: "review", details: { address, model, name, location: read("location") || null }, token });
  }

  return (
    <>
      <p>
        Use HTTPS where available. A bare address uses unencrypted HTTP with Digest authentication. Only use a trusted
        network.
      </p>
      <form id={formId} method="dialog" autoComplete="off" onSubmit={submit}>
        <Field label="Address" name="address" required defaultValue={initial?.address} {...type?.address} />
        <Field
          label="PrusaLink API key"
          name="token"
          type="password"
          required
          autoComplete="off"
          hint={type?.key.hint}
        />
        <Select label="Model" name="model" required defaultValue={selected?.id ?? ""}>
          <option value="" disabled>
            Choose a model
          </option>
          {catalog.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </Select>
        <Field label="Shared name" name="name" required maxLength={256} defaultValue={initial?.name} />
        <Field
          label="Shared location (optional)"
          name="location"
          maxLength={locationMaxLength}
          defaultValue={initial?.location ?? ""}
        />
        {notice && <Banner>{notice}</Banner>}
      </form>
    </>
  );
}

function SharingPreview({ name, model, location }: Omit<Details, "address">) {
  return (
    <>
      <dl>
        <dt>Name</dt>
        <dd>{name}</dd>
        <dt>Model</dt>
        <dd>{model.name}</dd>
        <dt>Location</dt>
        <dd>{location ?? "No location"}</dd>
      </dl>
      <p>
        Everyone in the workshop, including guests in open workshops, can see these details, the local address, printer
        status and jobs. Workshop permissions determine who can control the printer.
      </p>
      <p>Your Prusa Connect account and any Buddy3D camera feed stay private.</p>
      <p>Prism3D checks that both connections identify the same printer before sharing it.</p>
    </>
  );
}
