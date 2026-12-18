// The rules the Spoolman-compatible API's document is held to (ADR 0014), on top of Spectral's own
// OpenAPI rules, which also validate every example against its schema. Run `bun run api:lint`.
// How closely it follows Spoolman itself is checked by `__tests__/upstream.test.ts`, not here.
import { createRulesetFunction } from "@stoplight/spectral-core";
import { oas } from "@stoplight/spectral-rulesets";

const methods = ["get", "put", "post", "patch", "delete"];
const operations = `$.paths[*][${methods.join(",")}]`;

const operationRule = (check) =>
  createRulesetFunction({ input: null, options: null }, (operation, _options, context) =>
    check(operation, context.path),
  );

/** Every operation describes the allowlist's refusal. */
const refused = operationRule((operation, path) =>
  operation.responses?.["403"]
    ? []
    : [{ message: "Describe the 403 for an address not on the allowlist.", path: [...path, "responses"] }],
);

/** Errors are Spoolman's `{"message": …}`, except a 422, which is its validation error. */
const messages = operationRule((operation, path) =>
  Object.entries(operation.responses ?? {})
    .filter(([status]) => /^[45]/.test(status) && status !== "422")
    .filter(([, response]) => {
      const schema = response.content?.["application/json"]?.schema;
      return !(schema?.required?.includes("message") && schema.properties?.message?.type === "string");
    })
    .map(([status]) => ({
      message: `Answer ${status} as Spoolman's {"message": …}.`,
      path: [...path, "responses", status],
    })),
);

/** Every JSON request and answer body has an example, so Spectral checks one against its schema. */
const examples = operationRule((operation, path) => {
  const bodies = [
    ["requestBody", operation.requestBody],
    ...Object.entries(operation.responses ?? {}).map(([status, response]) => [`responses/${status}`, response]),
  ];
  return bodies.flatMap(([where, body]) =>
    Object.entries(body?.content ?? {})
      .filter(([, media]) => media.example === undefined && media.examples === undefined)
      .map(([type]) => ({ message: `Give ${where} (${type}) an example.`, path: [...path, ...where.split("/")] })),
  );
});

/** A schema's types, whether written as one string or as a list. */
const types = (schema) => (Array.isArray(schema?.type) ? schema.type : schema?.type ? [schema.type] : []);

/** Calls `visit` on every schema inside `schema`. */
function walk(schema, path, visit, seen = new Set()) {
  if (!schema || typeof schema !== "object" || seen.has(schema)) return;
  seen.add(schema);
  visit(schema, path);
  for (const [name, child] of Object.entries(schema.properties ?? {})) {
    walk(child, [...path, "properties", name], visit, seen);
  }
  if (schema.items) walk(schema.items, [...path, "items"], visit, seen);
  if (typeof schema.additionalProperties === "object") {
    walk(schema.additionalProperties, [...path, "additionalProperties"], visit, seen);
  }
  for (const word of ["oneOf", "anyOf", "allOf"]) {
    (schema[word] ?? []).forEach((child, index) => walk(child, [...path, word, index], visit, seen));
  }
}

/** In an answer, a missing value is left out, as Spoolman leaves it out, never sent as `null`. */
const leftOut = createRulesetFunction({ input: null, options: null }, (schemas) =>
  Object.entries(schemas ?? {})
    .filter(([name]) => !name.endsWith("Parameters"))
    .flatMap(([name, schema]) => {
      const found = [];
      walk(schema, ["components", "schemas", name], (node, path) => {
        if (types(node).includes("null")) found.push({ message: "Leave a missing value out; never send null.", path });
      });
      return found;
    }),
);

/** Every operation can succeed, except one marked `x-refused`, which Prism3D always refuses. */
const succeeds = operationRule((operation, path) =>
  operation["x-refused"] === true || Object.keys(operation.responses ?? {}).some((status) => /^[23]/.test(status))
    ? []
    : [{ message: "Describe a 2xx answer, or mark an operation that is always refused x-refused.", path: [...path, "responses"] }],
);

/** Each place the document differs from Spoolman says why. */
const explained = createRulesetFunction({ input: null, options: null }, (reason, _options, context) =>
  typeof reason === "string" && /\bADR \d{4}\b/.test(reason)
    ? []
    : [{ message: "Say why this differs from Spoolman, naming the ADR that decides it.", path: context.path }],
);

export default {
  extends: [[oas, "recommended"]],
  rules: {
    "operation-success-response": "off",
    "spoolman-succeeds": {
      description: "Every operation can succeed, unless it is marked x-refused.",
      given: operations,
      severity: "error",
      then: { function: succeeds },
    },
    "spoolman-refused": {
      description: "Every operation describes the allowlist's 403 (ADR 0014).",
      given: operations,
      severity: "error",
      then: { function: refused },
    },
    "spoolman-messages": {
      description: 'Errors are Spoolman\'s {"message": …}, and a 422 its validation error.',
      given: operations,
      severity: "error",
      then: { function: messages },
    },
    "spoolman-examples": {
      description: "Every JSON request and answer body has an example.",
      given: operations,
      severity: "error",
      then: { function: examples },
    },
    "spoolman-left-out": {
      description: "Answers leave a missing value out rather than send null.",
      given: "$.components.schemas",
      severity: "error",
      then: { function: leftOut },
    },
    "spoolman-differences-explained": {
      description: "Every x-differs names the ADR that decides it.",
      given: "$..x-differs",
      severity: "error",
      then: { function: explained },
    },
  },
};
