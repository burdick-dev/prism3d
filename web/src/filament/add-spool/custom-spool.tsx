import { type ReactNode, useState } from "react";
import { Banner } from "../../ui";
import { getFilament } from "../data/catalog";
import { useArrivalFocus } from "../data/location";
import { getSpoolValues, type Values } from "../data/spool-details";
import { getSpool } from "../data/spools";
import { useLoad } from "../data/use-catalog";
import { Link } from "../link";
import { CustomAdding } from "./custom-adding";
import { BLANK, formOf, likeForm, type Start, valuesOfFilament } from "./custom-form";
import type { Form } from "./form";
import { StartFrom } from "./start-from";
import "./custom-spool.css";
import { catalogAddress } from "../data/remembered-search";

/** What the chosen start gives: its values, the form filled from it, and where they came from. */
type Loaded = { values: Values; form: Form; source: string } | "missing";

async function load(start: Start, like: boolean): Promise<Loaded> {
  if (start.kind === "blank") return { values: BLANK, form: formOf(BLANK, null), source: "the catalog" };
  if (start.kind === "filament") {
    const page = await getFilament(start.id);
    if (!page) return "missing";
    const values = valuesOfFilament(page.filament);
    return { values, form: formOf(values, null), source: `${values.brand} ${values.filament.name}` };
  }
  const [answer, spool] = await Promise.all([getSpoolValues(start.code), getSpool(start.code)]);
  if (!answer.ok || !spool) return "missing";
  const form = like ? likeForm(answer.value, spool) : formOf(answer.value.values, spool);
  return { values: answer.value.values, form, source: `spool ${spool.code}` };
}

const keyOf = (start: Start) =>
  start.kind === "filament" ? `filament ${start.id}` : start.kind === "spool" ? `spool ${start.code}` : "blank";

/**
 * Add a custom spool (Figma 298:2778): a spool the catalog does not have, its values started from
 * a catalog filament, one of your spools, or nothing. `filament` or `like` (a spool's code, for
 * Add another like this) in the address choose where it starts.
 */
export function CustomSpool({ params }: { params: URLSearchParams }) {
  // Codes are kept in capitals, so a code typed in lower case still names the spool it started from.
  const like = params.get("like")?.toUpperCase() || null;
  const [start, setStart] = useState<Start>(() => {
    if (like !== null) return { kind: "spool", code: like };
    const filament = params.get("filament");
    return filament ? { kind: "filament", id: filament } : { kind: "filament", id: "" };
  });
  const chosen = start.kind === "blank" || (start.kind === "filament" ? start.id !== "" : start.code !== "");
  const key = keyOf(start);
  const { value, error } = useLoad<Loaded | null>(key, async () =>
    chosen ? load(start, start.kind === "spool" && start.code === like) : null,
  );
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const intro: ReactNode = (
    <>
      <Link className="back" href={catalogAddress()}>
        ← Catalog
      </Link>
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          Add a custom spool
        </h1>
        <p>A spool the catalog doesn’t have. Start from a catalog filament and set its color, or start blank.</p>
      </header>
    </>
  );
  const startFrom = (
    <>
      <StartFrom
        start={start}
        name={start.kind === "filament" && value && value !== "missing" ? value.source : null}
        onStart={setStart}
      />
      {error ? <Banner>{error}</Banner> : null}
      {value === "missing" ? <Banner>That is no longer there. Choose another to start from.</Banner> : null}
    </>
  );
  if (!value || value === "missing") {
    return (
      <div className="add-spool custom-spool">
        {intro}
        <div className="add-columns">
          <div className="add-main">{startFrom}</div>
        </div>
      </div>
    );
  }
  return <CustomAdding key={key} intro={intro} startFrom={startFrom} start={start} loaded={value} />;
}
