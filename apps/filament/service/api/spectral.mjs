// The rules the public filament API's document is held to (ADR 0021), on top of Spectral's own
// OpenAPI rules, which also validate every example against its schema. Run `bun run api:lint`.
import { createRulesetFunction } from "@stoplight/spectral-core";
import { casing } from "@stoplight/spectral-functions";
import { oas } from "@stoplight/spectral-rulesets";

const methods = ["get", "put", "post", "patch", "delete"];

/** The token endpoint follows OAuth, not this API's own conventions. */
const isToken = (operation) => operation?.operationId === "getToken";

/** A schema's types, whether written as one string or as a list. */
const types = (schema) => (Array.isArray(schema?.type) ? schema.type : schema?.type ? [schema.type] : []);

/** Calls `visit` on every schema inside `schema`, with the property name it sits under. */
function walk(schema, path, visit, key = null, seen = new Set()) {
  if (!schema || typeof schema !== "object" || seen.has(schema)) return;
  seen.add(schema);
  visit(schema, path, key);
  for (const [name, child] of Object.entries(schema.properties ?? {})) {
    walk(child, [...path, "properties", name], visit, name, seen);
  }
  if (schema.items) walk(schema.items, [...path, "items"], visit, key, seen);
  for (const word of ["oneOf", "anyOf", "allOf"]) {
    (schema[word] ?? []).forEach((child, index) => walk(child, [...path, word, index], visit, key, seen));
  }
}

const operationRule = (check) =>
  createRulesetFunction({ input: null, options: null }, (operation, _options, context) =>
    isToken(operation) ? [] : check(operation, context.path),
  );

/** Every operation names at least one scope. */
const scoped = operationRule((operation, path) => {
  const security = operation.security ?? [];
  const named = security.some((requirement) => Object.values(requirement).some((scopes) => scopes.length > 0));
  return named ? [] : [{ message: "Name the scopes this operation needs in `security`.", path }];
});

/** Every operation answers a missing token, a missing scope and an unknown resource or unoffered API. */
const answersRefusals = operationRule((operation, path) =>
  ["401", "403", "404"]
    .filter((status) => !operation.responses?.[status])
    .map((status) => ({ message: `Describe the ${status} answer.`, path: [...path, "responses"] })),
);

/** Every error is an RFC 9457 problem. */
const problems = operationRule((operation, path) =>
  Object.entries(operation.responses ?? {})
    .filter(([status]) => /^[45]/.test(status))
    .filter(([, response]) => !response.content?.["application/problem+json"])
    .map(([status]) => ({
      message: `Answer ${status} as application/problem+json.`,
      path: [...path, "responses", status],
    })),
);

/** Every JSON request and answer body has an example. A label's PNG, SVG or PDF needs none. */
const examples = createRulesetFunction({ input: null, options: null }, (operation, _options, context) => {
  const bodies = [
    ["requestBody", operation.requestBody],
    ...Object.entries(operation.responses ?? {}).map(([status, response]) => [`responses/${status}`, response]),
  ];
  return bodies.flatMap(([where, body]) =>
    Object.entries(body?.content ?? {})
      .filter(([type, media]) => type.endsWith("json") && media.example === undefined && media.examples === undefined)
      .map(([type]) => ({ message: `Give ${where} (${type}) an example.`, path: [...context.path, ...where.split("/")] })),
  );
});

/** A list answers `items` and `next`, and takes `limit` and `cursor`. */
const cursorLists = operationRule((operation, path) => {
  const schema = operation.responses?.["200"]?.content?.["application/json"]?.schema;
  if (!types(schema?.properties?.items).includes("array")) return [];
  const names = new Set((operation.parameters ?? []).map((parameter) => parameter.name));
  const problems = ["limit", "cursor"]
    .filter((name) => !names.has(name))
    .map((name) => ({ message: `A list takes \`${name}\`.`, path: [...path, "parameters"] }));
  if (!schema.properties.next || !schema.required?.includes("next")) {
    problems.push({ message: "A list answers `next`, `null` on its last page.", path: [...path, "responses", "200"] });
  }
  return problems;
});

/** In an answer, every property is present: a missing value is `null`, never left out. */
const everyPropertyPresent = createRulesetFunction({ input: null, options: null }, (schemas) =>
  Object.entries(schemas ?? {})
    .filter(([name]) => !name.endsWith("Request"))
    .flatMap(([name, schema]) => {
      const found = [];
      walk(schema, ["components", "schemas", name], (node, path) => {
        const missing = Object.keys(node.properties ?? {}).filter((property) => !node.required?.includes(property));
        if (missing.length) found.push({ message: `Require ${missing.join(", ")}; send null for a missing value.`, path });
      });
      return found;
    }),
);

/** A number is only ever an amount's `value`; anything else measured is an amount with its unit. */
const amounts = createRulesetFunction({ input: null, options: null }, (schemas) =>
  Object.entries(schemas ?? {}).flatMap(([name, schema]) => {
    const found = [];
    walk(schema, ["components", "schemas", name], (node, path, key) => {
      if (types(node).includes("number") && key !== "value") {
        found.push({ message: "Send a measured value as an amount, {value, unit}.", path });
      }
    });
    return found;
  }),
);

const operations = `$.paths[*][${methods.join(",")}]`;

export default {
  extends: [[oas, "recommended"]],
  rules: {
    "prism3d-scoped": {
      description: "Every operation needs a scope (ADR 0021).",
      given: operations,
      severity: "error",
      then: { function: scoped },
    },
    "prism3d-refusals": {
      description: "Every operation describes 401, 403 and 404.",
      given: operations,
      severity: "error",
      then: { function: answersRefusals },
    },
    "prism3d-problem-errors": {
      description: "Errors are application/problem+json (RFC 9457).",
      given: operations,
      severity: "error",
      then: { function: problems },
    },
    "prism3d-examples": {
      description: "Every JSON request and answer body has an example.",
      given: operations,
      severity: "error",
      then: { function: examples },
    },
    "prism3d-cursor-lists": {
      description: "Lists use cursors: `items`, `next`, `limit` and `cursor`.",
      given: operations,
      severity: "error",
      then: { function: cursorLists },
    },
    "prism3d-every-property-present": {
      description: "Every property of an answer is required, and missing values are null.",
      given: "$.components.schemas",
      severity: "error",
      then: { function: everyPropertyPresent },
    },
    "prism3d-amounts": {
      description: "Measured values are amount objects with a unit.",
      given: "$.components.schemas",
      severity: "error",
      then: { function: amounts },
    },
    "prism3d-snake-case-properties": {
      description: "Property names are snake_case.",
      given: "$.components.schemas..properties[*]~",
      severity: "error",
      then: { function: casing, functionOptions: { type: "snake" } },
    },
    "prism3d-snake-case-parameters": {
      description: "Query and path parameter names are snake_case.",
      given: "$..parameters[?(@.in == 'query' || @.in == 'path')].name",
      severity: "error",
      then: { function: casing, functionOptions: { type: "snake" } },
    },
  },
};
