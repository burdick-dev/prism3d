import type { ChangeEvent } from "react";
import { counted } from "../data/format";
import { type Draft, type ImportSource, type Preview, sourceNames } from "../data/import";
import type { PickedFile, useImport } from "../data/use-import";
import { useNextNumber } from "../data/use-spools";

const kinds: { source: ImportSource; title: string; detail: string }[] = [
  {
    source: "spoolman",
    title: "Spoolman export",
    detail:
      "The CSV or JSON file from your Spoolman’s address /api/v1/export/spools?allow_archived=true. Spoolman 0.27 or later also brings NFC tag IDs.",
  },
  {
    source: "filament_profiles",
    title: "3D Filament Profiles",
    detail: "The CSV or JSON file from My Spools › Export.",
  },
];

const CURRENCIES = ["USD", "EUR", "GBP", "CAD", "AUD"];

type Flow = ReturnType<typeof useImport>;

/** Step 1, File (Figma 292:2992): which app the file is from, the file, and how it comes in. */
export function FileStep({ flow }: { flow: Flow }) {
  return (
    <>
      <section className="import-card" aria-labelledby="import-kind">
        <h2 id="import-kind">Which kind of file?</h2>
        <div className="import-kinds" role="radiogroup" aria-labelledby="import-kind">
          {kinds.map((kind) => (
            <label key={kind.source} className="import-kind">
              <span>
                <input
                  type="radio"
                  name="import-source"
                  checked={flow.source === kind.source}
                  onChange={() => void flow.pick(kind.source, flow.file)}
                />
                {kind.title}
              </span>
              <small>{kind.detail}</small>
            </label>
          ))}
        </div>
        <FileBox flow={flow} />
      </section>
      {flow.preview && flow.draft ? (
        <HowItComesIn preview={flow.preview} draft={flow.draft} change={flow.change} />
      ) : null}
    </>
  );
}

function FileBox({ flow }: { flow: Flow }) {
  async function choose(event: ChangeEvent<HTMLInputElement>) {
    const chosen = event.target.files?.[0];
    if (!chosen) return;
    const file: PickedFile = { name: chosen.name, text: await chosen.text() };
    await flow.pick(flow.source, file);
  }
  return (
    <div className="import-file">
      <div>
        <strong>{flow.file?.name ?? "No file chosen"}</strong>
        <small>{fileDetail(flow)}</small>
      </div>
      <label className="pill secondary">
        {flow.file ? "Choose another file" : "Choose a file"}
        <input className="visually-hidden" type="file" accept=".csv,.json" onChange={(event) => void choose(event)} />
      </label>
    </div>
  );
}

function fileDetail({ source, file, preview, busy }: Flow): string {
  if (!file) return "The CSV or JSON file you exported.";
  if (!source) return "Choose which kind of file it is.";
  if (busy) return "Reading the file…";
  if (!preview) return "";
  const format = /^\s*[[{]/.test(file.text) ? "JSON" : "CSV";
  const spools = counted(preview.file.spools, "spool", "spools");
  return `${sourceNames[source]} ${format} · ${spools} · ${counted(preview.file.filaments, "filament", "filaments")}`;
}

type Change = (next: Partial<Draft>) => void;

function HowItComesIn({ preview, draft, change }: { preview: Preview; draft: Draft; change: Change }) {
  const next = useNextNumber() ?? 1;
  const { prices, used_up: usedUp } = preview.file;
  return (
    <section className="import-card" aria-labelledby="import-how">
      <h2 id="import-how">How it comes in</h2>
      <dl className="import-terms">
        <div>
          <dt>Spool numbers</dt>
          <dd>New spools are numbered from #{next}.</dd>
        </div>
        {preview.refills.length > 0 ? (
          <div>
            <dt>Refills</dt>
            <dd>
              Spools marked Refill come in as bought as a refill. Their empty-spool weight becomes a reusable spool
              type, which you name on the next step.
            </dd>
          </div>
        ) : null}
        <div>
          <dt>Locations</dt>
          <dd>
            Each location is matched to one of your places. You pick when it isn’t clear, and OK each new place, on step
            3.
          </dd>
        </div>
        {prices.without_currency > 0 ? (
          <Prices without={prices.without_currency} priced={prices.priced} draft={draft} change={change} />
        ) : null}
      </dl>
      {usedUp > 0 ? (
        <label className="import-check">
          <input
            type="checkbox"
            checked={draft.usedUp}
            onChange={(event) => change({ usedUp: event.target.checked })}
          />
          Bring in the {usedUp} used-up {usedUp === 1 ? "spool" : "spools"} too, as empty, so what you paid and when is
          kept
        </label>
      ) : null}
    </section>
  );
}

function Prices({ without, priced, draft, change }: { without: number; priced: number; draft: Draft; change: Change }) {
  const currencies = CURRENCIES.includes(draft.currency) ? CURRENCIES : [draft.currency, ...CURRENCIES];
  return (
    <div>
      <dt>Prices</dt>
      <dd className="import-prices">
        {without} of {priced} prices have no currency. They are in:
        <select
          aria-label="Currency"
          value={draft.currency}
          onChange={(event) => change({ currency: event.target.value })}
        >
          {currencies.map((currency) => (
            <option key={currency}>{currency}</option>
          ))}
        </select>
      </dd>
    </div>
  );
}
