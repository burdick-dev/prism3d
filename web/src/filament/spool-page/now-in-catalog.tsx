import "./now-in-catalog.css";

/**
 * A custom spool the catalog now has (Figma: the spool page's 298:3353, My spools' 299:3089): what
 * it is, and Review and link, which opens Link to the catalog.
 */
export function NowInCatalog({ title, detail, onReview }: { title: string; detail: string; onReview: () => void }) {
  return (
    <section className="now-in-catalog" aria-label={title}>
      <div>
        <p className="now-in-catalog-title">{title}</p>
        <p className="spool-note">{detail}</p>
      </div>
      <button type="button" className="pill secondary" onClick={onReview}>
        Review and link
      </button>
    </section>
  );
}
