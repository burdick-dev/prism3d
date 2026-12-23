import {
  type ComponentPropsWithRef,
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
  useId,
} from "react";

export function Button({
  variant = "primary",
  className,
  ...props
}: ComponentPropsWithRef<"button"> & { variant?: "primary" | "secondary" }) {
  const tone = variant === "secondary" ? "secondary" : undefined;
  return <button className={[tone, className].filter(Boolean).join(" ") || undefined} {...props} />;
}

export function Field({
  label,
  hint,
  ...props
}: { label: string; hint?: string | undefined } & InputHTMLAttributes<HTMLInputElement>) {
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

/** A notice that screen readers announce as soon as it appears. `code` names what it stands for, for a test. */
export function Banner({ children, code }: { children: ReactNode; code?: string | undefined }) {
  return (
    <p className="banner" role="alert" data-error={code}>
      {children}
    </p>
  );
}

export function PageHeader({
  title,
  detail,
  action,
}: {
  title: string;
  detail?: string | undefined;
  action?: ReactNode;
}) {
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
