import { type FormEvent, type ReactNode, useState } from "react";
import { Banner, Button } from "../../ui";
import type { Color, Filament } from "../data/catalog";
import { navigate, useArrivalFocus } from "../data/location";
import { addSpools } from "../data/spools";
import { useFilament } from "../data/use-catalog";
import { useNarrow } from "../data/use-narrow";
import { useNextNumber } from "../data/use-spools";
import { Link } from "../link";
import { FilamentCard, SizeCard, TagsCard, ThisSpoolCard } from "./cards";
import { blank, type Form, request } from "./form";
import "./add-spool.css";

export const ADD_SPOOL = "/filament/spools/new";

/** Where Add a spool opens for a color of a filament. */
export const addSpoolHref = (filament: string, color: string) =>
  `${ADD_SPOOL}?${new URLSearchParams({ filament, color })}`;

/** Adds spools of one catalog color (#10, #123 step 5.2). */
export function AddSpool({ search }: { search: string }) {
  const params = new URLSearchParams(search);
  const { page, missing, error } = useFilament(params.get("filament") ?? "");
  const color = page?.filament.colors.find((each) => each.id === params.get("color")) ?? null;
  const heading = useArrivalFocus<HTMLHeadingElement>(page !== null || missing || error !== null);
  const back = (
    <Link className="back" href="/filament/catalog">
      ← Catalog
    </Link>
  );
  if (page && color) return <Adding key={color.id} filament={page.filament} color={color} back={back} />;
  const lost = missing || (page !== null && !color);
  return (
    <>
      {back}
      {error ? <Banner>{error}</Banner> : null}
      {lost ? (
        <div className="empty">
          <h1 ref={heading} tabIndex={-1}>
            Color not found
          </h1>
          <p>The catalog has no such color. Choose one from a filament's page.</p>
        </div>
      ) : null}
      {!page && !lost && !error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
    </>
  );
}

type AddingProps = { filament: Filament; color: Color; back: ReactNode };

function Adding({ filament, color, back }: AddingProps) {
  const narrow = useNarrow();
  const next = useNextNumber();
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const [form, setForm] = useState<Form>(() => blank(color));
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  async function save(event: FormEvent) {
    event.preventDefault();
    const checked = request(form, color);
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
    <form className="add-spool" onSubmit={(event) => void save(event)} noValidate>
      {back}
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          Add a spool
        </h1>
        {narrow ? null : (
          <p>
            {filament.brand.name} {filament.name} in {color.name}, from the Open Filament Database.
          </p>
        )}
      </header>
      <div className="add-columns">
        <div className="add-main">
          <FilamentCard filament={filament} color={color} />
          <SizeCard color={color} form={form} setForm={setForm} />
          <ThisSpoolCard form={form} setForm={setForm} />
          {narrow ? null : <TagsCard form={form} setForm={setForm} />}
        </div>
        <div className="add-side">
          {next !== null ? <NumberNote next={next} narrow={narrow} /> : null}
          {failure ? <Banner>{failure}</Banner> : null}
          <Button type="submit" disabled={saving}>
            {saving ? "Saving…" : "Save"}
          </Button>
        </div>
      </div>
    </form>
  );
}

function NumberNote({ next, narrow }: { next: number; narrow: boolean }) {
  return (
    <p className="number-note">
      This spool becomes #{next}.{narrow ? null : ` Adding more than one numbers them from #${next} up.`}
    </p>
  );
}
