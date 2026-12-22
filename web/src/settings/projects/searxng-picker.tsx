import { type FormEvent, useState } from "react";
import { missingEngines } from "../../projects/data/searxng";
import { Banner, Button } from "../../ui";
import { CatalogNotice, catalogUnavailable, type EnginesState } from "./searxng-summary";

type PickerProps = EnginesState & { cancel: () => void; saved: () => void };
type Catalog = EnginesState["catalog"];

function useEngineDraft(data: Catalog["data"]) {
  const [edited, setEdited] = useState<string[]>();
  const selected = edited ?? data?.selected ?? [];
  const available = data?.available ?? [];
  // Recheck the draft against the current list so a reload can't submit a retired engine.
  const chosen = available.filter((name) => selected.includes(name));
  function toggle(name: string, checked: boolean) {
    setEdited(checked ? [...chosen, name] : chosen.filter((engine) => engine !== name));
  }
  return { chosen, toggle };
}

export function EnginePicker({ catalog, save, cancel, saved }: PickerProps) {
  const draft = useEngineDraft(catalog.data);
  const locked = save.isPending || catalog.isFetching;
  const saveDisabled = locked || catalog.isError || draft.chosen.length === 0;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!saveDisabled) save.mutate(draft.chosen, { onSuccess: saved });
  }

  return (
    <form className="discover-settings-form searxng-form" onSubmit={submit}>
      <p>
        These are the general web engines this installation’s built-in search offers. Every search is sent to each
        engine you tick. Nothing else is used in place of an engine that stops answering.
      </p>
      <CatalogNotice catalog={catalog} />
      <EngineOptions catalog={catalog} draft={draft} disabled={locked} />
      {save.isError && (
        <Banner code="save_failed">Could not save SearXNG engines. Try saving again or reload the engine list.</Banner>
      )}
      <p role="status">{draft.chosen.length} selected. Save is off while nothing is ticked.</p>
      <PickerActions catalog={catalog} save={save} saveDisabled={saveDisabled} cancel={cancel} />
    </form>
  );
}

function PickerActions({
  catalog,
  save,
  saveDisabled,
  cancel,
}: Omit<PickerProps, "saved"> & { saveDisabled: boolean }) {
  const retry = retryLabel(catalog, save.isError);
  return (
    <div className="discover-settings-actions">
      <Button type="submit" disabled={saveDisabled}>
        {save.isPending ? "Saving…" : "Save"}
      </Button>
      <Button type="button" variant="secondary" disabled={save.isPending} onClick={cancel}>
        Cancel
      </Button>
      {retry && (
        <Button type="button" variant="secondary" disabled={catalog.isFetching} onClick={() => void catalog.refetch()}>
          {retry}
        </Button>
      )}
    </div>
  );
}

function retryLabel(catalog: Catalog, failedSave: boolean) {
  if (failedSave) return "Reload engine list";
  if (catalogUnavailable(catalog)) return "Try again";
  return undefined;
}

function EngineOptions({
  catalog,
  draft: { chosen, toggle },
  disabled,
}: {
  catalog: Catalog;
  draft: ReturnType<typeof useEngineDraft>;
  disabled: boolean;
}) {
  const { data } = catalog;
  if (!data?.available || catalog.isError) return null;
  const { available } = data;
  const missing = missingEngines(data);
  return (
    <fieldset className="searxng-options" disabled={disabled}>
      <legend>Available engines</legend>
      {available.length === 0 && <p>No engines are available to select.</p>}
      {missing.map((engine) => (
        <div className="searxng-removed" key={engine}>
          <label>
            <input type="checkbox" checked disabled />
            {engine}
          </label>
          <p>Removed when you save</p>
        </div>
      ))}
      {available.map((engine) => (
        <label key={engine}>
          <input
            type="checkbox"
            checked={chosen.includes(engine)}
            onChange={({ target }) => toggle(engine, target.checked)}
          />
          {engine}
        </label>
      ))}
    </fieldset>
  );
}
