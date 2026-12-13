import { CUSTOM_SPOOL } from "../data/spool-details";
import { Link } from "../link";

/** The way to Add a custom spool, wherever the catalog has nothing that fits. */
export function NotInCatalog() {
  return (
    <p className="not-in-catalog">
      Not in the catalog? <Link href={CUSTOM_SPOOL}>Add a custom spool</Link>
    </p>
  );
}
