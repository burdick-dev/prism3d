import { resolve } from "node:path";
import { checkHelp } from "./src/help/repository.ts";

const problems = checkHelp(resolve(import.meta.dirname, "../.."));
for (const problem of problems) console.error(JSON.stringify(problem));
if (problems.length) process.exit(1);
