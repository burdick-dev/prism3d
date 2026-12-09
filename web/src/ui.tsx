import {
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
  useId,
} from "react";

export function Button({
  variant = "primary",
  className,
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "secondary" }) {
  const tone = variant === "secondary" ? "secondary" : undefined;
  return <button className={[tone, className].filter(Boolean).join(" ") || undefined} {...props} />;
}

export function Field({
  label,
  hint,
  ...props
}: { label: string; hint?: string } & InputHTMLAttributes<HTMLInputElement>) {
  const hintId = useId();
  // The hint stays outside the label, so it describes the field instead of joining its name.
  return (
    <div className="field">
      <label>
        {label}
        <input aria-describedby={hint ? hintId : undefined} {...props} />
      </label>
      {hint ? (
        <span id={hintId} className="hint">
          {hint}
        </span>
      ) : null}
    </div>
  );
}

export function Select({ label, children, ...props }: { label: string } & SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <label>
      {label}
      <select {...props}>{children}</select>
    </label>
  );
}

/** A notice that screen readers announce as soon as it appears. */
export function Banner({ children }: { children: ReactNode }) {
  return (
    <p className="banner" role="alert">
      {children}
    </p>
  );
}

export function PageHeader({ title, detail, action }: { title: string; detail?: string; action?: ReactNode }) {
  return (
    <header className="heading">
      <div>
        <h1>{title}</h1>
        {detail ? <p>{detail}</p> : null}
      </div>
      {action}
    </header>
  );
}

/**
 * A fleet count with its status dot. `short` is the label on a phone, where the counts are chips;
 * the stylesheet shows one label or the other.
 */
export function Count({ label, short, tone, value }: { label: string; short?: string; tone: string; value: number }) {
  return (
    <div className={`count ${tone}`}>
      <span>
        <i aria-hidden="true" />
        <span className="long">{label}</span>
        <span className="short">{short ?? label}</span>
      </span>
      <strong>{value}</strong>
    </div>
  );
}
