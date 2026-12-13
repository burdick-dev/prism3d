import { type FormEvent, type ReactNode, useState } from "react";
import { Banner, Button } from "../../ui";
import { addSpools } from "../data/add-spools";
import { navigate } from "../data/location";
import type { Values } from "../data/spool-details";
import { useNextNumber } from "../data/use-spools";
import type { Field } from "../spool-page/details-form";
import { SizeCard, TagsCard, ThisSpoolCard } from "./cards";
import { customRequest, MAIN, MORE, type Start, sizedOf, textsOf } from "./custom-form";
import type { Form } from "./form";

type Props = {
  intro: ReactNode;
  startFrom: ReactNode;
  start: Start;
  loaded: { values: Values; form: Form; source: string };
};

/** Add a custom spool's form once its values have started from something (Figma 298:2778). */
export function CustomAdding({ intro, startFrom, start, loaded }: Props) {
  const next = useNextNumber();
  const [form, setForm] = useState<Form>(loaded.form);
  const [typed, setTyped] = useState(() => textsOf(loaded.values));
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const sized = sizedOf(loaded.values);

  async function save(event: FormEvent) {
    event.preventDefault();
    const checked = customRequest(form, loaded.values, typed, start);
    if (!checked.ok) return setFailure(checked.error);
    setSaving(true);
    try {
      const added = await addSpools(checked.body);
      if (!added.ok) return setFailure(added.error);
      const [first] = added.numbers;
      navigate(added.numbers.length === 1 && first !== undefined ? `/filament/spools/${first}` : "/filament/spools");
    } finally {
      setSaving(false);
    }
  }

  return (
    <form className="add-spool custom-spool" onSubmit={(event) => void save(event)} noValidate>
      {intro}
      <div className="add-columns">
        <div className="add-main">
          {startFrom}
          <ValuesCard typed={typed} onType={(key, text) => setTyped((current) => ({ ...current, [key]: text }))} />
          <SizeCard color={sized} form={form} setForm={setForm} source={loaded.source} />
          <ThisSpoolCard form={form} setForm={setForm} />
          <TagsCard form={form} setForm={setForm} />
        </div>
        <div className="add-side">
          {next !== null ? (
            <p className="number-note">
              This spool becomes #{next}. Adding more than one numbers them from #{next} up.
            </p>
          ) : null}
          {failure ? <Banner>{failure}</Banner> : null}
          <Button type="submit" disabled={saving}>
            {saving ? "Saving…" : "Save"}
          </Button>
        </div>
      </div>
    </form>
  );
}

/** Filament and colour (Figma 298:2929): the main values, and More details folded away. */
function ValuesCard({ typed, onType }: { typed: Record<string, string>; onType: (key: string, text: string) => void }) {
  const [more, setMore] = useState(false);
  const input = (field: Field) => (
    <label key={field.key} className="spool-field">
      <span>{field.label}</span>
      <input
        value={typed[field.key] ?? ""}
        placeholder={field.key === "color.transmission_distance" ? "Optional" : undefined}
        onChange={(event) => onType(field.key, event.target.value)}
      />
    </label>
  );
  return (
    <section className="add-card" aria-labelledby="values-title">
      <h2 id="values-title">Filament and colour</h2>
      <div className="add-fields">{MAIN.map(input)}</div>
      <button type="button" className="more-details" aria-expanded={more} onClick={() => setMore((open) => !open)}>
        More details {more ? "▾" : "▸"} <small>Temperatures, drying and density</small>
      </button>
      {more ? <div className="add-fields">{MORE.map(input)}</div> : null}
    </section>
  );
}
