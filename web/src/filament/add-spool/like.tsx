import { Banner } from "../../ui";
import { getFilament } from "../data/catalog";
import { getSpoolValues } from "../data/spool-details";
import { getSpool } from "../data/spools";
import { useLoad } from "../data/use-catalog";
import { Link } from "../link";
import { Adding } from "./adding";
import { likeForm } from "./custom-form";
import { CustomSpool } from "./custom-spool";

/**
 * Add another like this (Figma 300:2997): Add a spool of the spool's catalog color, or Add a
 * custom spool for a custom spool, filled with its values, size, how it was bought, seller,
 * purchase order number and price. Its weight, place, tags, notes, lot and bought date are the new spool's own.
 */
export function AddLike({ params }: { params: URLSearchParams }) {
  const number = Number(params.get("like"));
  const { value, error } = useLoad(`like ${number}`, async () => {
    const [spool, values] = await Promise.all([getSpool(number), getSpoolValues(number)]);
    if (!spool || !values.ok) return "missing" as const;
    if (spool.custom || !spool.filament?.id || !spool.color?.id) return { custom: true as const };
    const page = await getFilament(spool.filament.id);
    const color = page?.filament.colors.find((each) => each.id === spool.color?.id);
    if (!page || !color) return "missing" as const;
    return {
      custom: false as const,
      filament: page.filament,
      color,
      form: { ...likeForm(values.value, spool), like: number },
    };
  });
  const back = (
    <Link className="back" href={`/filament/spools/${number}`}>
      ← Spool #{number}
    </Link>
  );
  if (value && value !== "missing") {
    if (value.custom) return <CustomSpool params={params} />;
    return <Adding filament={value.filament} color={value.color} back={back} initial={value.form} />;
  }
  return (
    <>
      {back}
      {error ? <Banner>{error}</Banner> : null}
      {value === "missing" ? <Banner>That spool or its color is no longer there to copy.</Banner> : null}
      {!value && !error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
    </>
  );
}
