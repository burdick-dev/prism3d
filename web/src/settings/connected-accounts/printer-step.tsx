import { type ReactNode, useEffect, useRef } from "react";

export function printerCount(count: number) {
  return `${count} printer${count === 1 ? "" : "s"}`;
}

// A step replaces the previous controls, including the one that held focus.
export function Step({ children }: { children: ReactNode }) {
  const text = useRef<HTMLParagraphElement>(null);
  useEffect(() => text.current?.focus(), []);
  return (
    <p ref={text} tabIndex={-1}>
      {children}
    </p>
  );
}
