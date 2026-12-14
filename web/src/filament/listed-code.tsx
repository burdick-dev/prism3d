/** The code after a spool's color on a list, set apart and quieter: "Aqua Blue · K7Q2M". */
export function ListedCode({ code }: { code: string }) {
  return <span className="listed-code"> · {code}</span>;
}
