import { useState } from "react";
import { Banner } from "../../ui";
import { grams } from "../data/format";
import { getReusableSpools, type ReusableSpool } from "../data/spool-changes";
import { useLoad } from "../data/use-catalogue";
import { AddType } from "../spool-page/put-on";

/** The reusable spool types a refill can go on (Figma 146:2253, phone 149:2811). */
export function ReusableCard() {
  const { value, error } = useLoad<ReusableSpool[]>("reusable spools", getReusableSpools);
  const [added, setAdded] = useState<ReusableSpool[]>([]);
  const types = [...(value ?? []), ...added];
  return (
    <section className="place-card reusable-card" aria-label="Reusable spools">
      <header className="place-head">
        <div>
          <h3>Reusable spools</h3>
          <p>Empty spools a refill can go on</p>
        </div>
      </header>
      <AddType
        label="+ Type"
        className="text-link reusable-type"
        onAdded={(type) => setAdded((list) => [...list, type])}
      />
      {error ? <Banner>The reusable spools could not be read. Reload the page to try again.</Banner> : null}
      <ul>
        {types.map((type) => (
          <li key={type.id}>
            <strong>{type.name}</strong>
            <small>{grams(type.empty_grams)} empty</small>
          </li>
        ))}
      </ul>
      <p className="place-note">Putting a refill on one of these sets its empty weight for weighing.</p>
    </section>
  );
}
