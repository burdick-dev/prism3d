import { useState } from "react";
import { Banner, Button, Select } from "../ui";
import { Conflict, type Printer, type Setting, useChange } from "./data";

function useCaptureDraft(printers: Printer[], stale: boolean) {
  const [draft, setDraft] = useState<Record<string, Setting>>({});
  const [conflict, setConflict] = useState(false);
  const save = useChange();
  const changes = Object.values(draft);
  const current = new Map(printers.map(({ id, mode }) => [id, mode]));

  function review() {
    setDraft({});
    setConflict(true);
  }

  // A background refresh must not silently rebase an edit on a different mode.
  if (!save.isPending && changes.some(({ id, expected }) => current.get(id) !== expected)) review();

  function edit({ id, mode: expected }: Printer, mode: Printer["mode"]) {
    save.reset();
    setConflict(false);
    const next = { ...draft };
    if (mode === expected) delete next[id];
    else next[id] = { id, mode, expected };
    setDraft(next);
  }

  function apply() {
    save.mutate(
      { type: "settings", printers: changes },
      {
        onSuccess: () => setDraft({}),
        onError: (error) => {
          if (error instanceof Conflict) review();
        },
      },
    );
  }

  return { save, draft, edit, apply, conflict, dirty: changes.length > 0, disabled: stale || save.isPending };
}

function SaveStatus({ conflict, save }: { conflict: boolean; save: ReturnType<typeof useChange> }) {
  if (conflict) return <Banner>Capture settings changed. Review the current modes and make your changes again.</Banner>;
  if (save.isError) return <Banner>Could not save capture settings. Try again.</Banner>;
  if (save.isSuccess) return <p role="status">Capture settings saved.</p>;
  return null;
}

export function CaptureSettings({ printers, stale }: { printers: Printer[]; stale: boolean }) {
  const { save, draft, edit, apply, conflict, dirty, disabled } = useCaptureDraft(printers, stale);
  return (
    <section className="card tl-settings">
      <h2>Recording by printer</h2>
      <p>Off by default. Changes apply to new prints only.</p>
      {printers.length === 0 && <p>Add a printer to set up recording.</p>}
      {printers.map((printer) => (
        <Select
          key={printer.id}
          label={printer.name}
          value={draft[printer.id]?.mode ?? printer.mode}
          disabled={disabled}
          onChange={({ target }) => edit(printer, target.value as Printer["mode"])}
        >
          <option value="off">Off</option>
          <option value="layers">Layer capture</option>
          {printer.bambu && <option value="bambu">Import Bambu video</option>}
        </Select>
      ))}
      <p>For Bambu video, turn on recording in the slicer first. Import does not start or modify a print.</p>
      <p>
        Layer capture needs reported layer numbers and a shared camera. For a discovered Moonraker camera, set a manual
        camera URL or an explicit snapshot URL.
      </p>
      <SaveStatus conflict={conflict} save={save} />
      <Button disabled={!dirty || disabled} onClick={apply}>
        {save.isPending ? "Saving…" : "Apply to new prints"}
      </Button>
    </section>
  );
}
