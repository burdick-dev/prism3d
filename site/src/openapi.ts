import parsers from "@stoplight/spectral-parsers";
import { z } from "astro/zod";

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export class OpenApiReferenceError extends Error {
  constructor(readonly reference: string) {
    super(`Invalid or circular OpenAPI reference: ${reference}`);
  }
}

// Both contracts are self-contained. Never read a file or URL supplied by a reference.
function component(root: unknown, ref: string) {
  if (!ref.startsWith("#/components/")) throw new OpenApiReferenceError(ref);
  let target = root;
  for (const key of ref.slice(2).split("/")) {
    if (!object(target) || !Object.hasOwn(target, key)) throw new OpenApiReferenceError(ref);
    target = target[key];
  }
  return target;
}

function resolve(root: unknown, value: unknown, trail: readonly string[] = []): unknown {
  if (Array.isArray(value)) return value.map((item: unknown) => resolve(root, item, trail));
  if (!object(value)) return value;
  const { $ref, ...fields } = value;
  const siblings = Object.fromEntries(Object.entries(fields).map(([key, item]) => [key, resolve(root, item, trail)]));
  if ($ref === undefined) return siblings;
  if (typeof $ref !== "string" || trail.includes($ref)) throw new OpenApiReferenceError(String($ref));
  const definition = resolve(root, component(root, $ref), [...trail, $ref]);
  if (!object(definition)) throw new OpenApiReferenceError($ref);
  return { ...definition, ...siblings };
}

// Spectral validates the contracts. Check the fields the site consumes after resolving
// references, keeping the complete JSON schemas (including unions and constraints).
const schema = z.record(z.string(), z.unknown());
const content = z.record(
  z.string(),
  z.object({
    schema,
    examples: z.record(z.string(), z.object({ value: z.json() })).default({}),
  }),
);
const parameter = z.object({
  name: z.string(),
  in: z.string(),
  description: z.string().optional(),
  required: z.boolean().default(false),
  schema,
});
// These contracts use one OAuth grant, not alternative authentication methods.
const security = z.array(z.record(z.string(), z.array(z.string()))).max(1);
const operation = z.object({
  operationId: z.string().regex(/^[a-zA-Z0-9_-]+$/),
  tags: z.tuple([z.string()]),
  summary: z.string(),
  description: z.string().optional(),
  security: security.optional(),
  parameters: z.array(parameter).default([]),
  requestBody: z.object({ required: z.boolean().default(false), content }).optional(),
  responses: z.record(
    z.string(),
    z.object({
      description: z.string(),
      headers: z.record(z.string(), z.object({ description: z.string(), schema })).default({}),
      content: content.default({}),
    }),
  ),
  "x-refused": z.boolean().optional(),
});
const document = z.object({
  info: z.object({ title: z.string() }),
  servers: z.tuple([z.object({ url: z.string() })]),
  paths: z.record(z.string(), z.record(z.string(), z.unknown())),
  security: security.default([]),
  components: z.object({
    securitySchemes: z
      .record(
        z.string(),
        z.object({
          type: z.literal("oauth2"),
          flows: z.object({
            clientCredentials: z.object({ tokenUrl: z.string(), scopes: z.record(z.string(), z.string()) }),
          }),
        }),
      )
      .default({}),
  }),
});

function parse(source: string) {
  const { data, diagnostics } = parsers.parseYaml(source);
  if (diagnostics.length) throw new Error(`Invalid OpenAPI YAML: ${diagnostics[0]?.message}`);
  return document.parse(resolve(data, data));
}

function grants(api: z.infer<typeof document>, requirements: z.infer<typeof security>) {
  return Object.entries(requirements[0] ?? {}).map(([scheme, names]) => {
    const flow = api.components.securitySchemes[scheme]?.flows.clientCredentials;
    if (!flow) throw new Error(`Missing security scheme: ${scheme}`);
    const scopes = names.map((name) => {
      const description = flow.scopes[name];
      if (!description) throw new Error(`Missing OAuth scope: ${name}`);
      return { name, description };
    });
    return { tokenUrl: flow.tokenUrl, scopes };
  });
}

export function readOperations(api: string, source: string) {
  const contract = parse(source);
  const ids = new Set<string>();
  return Object.entries(contract.paths).flatMap(([path, { parameters, ...methods }]) => {
    const inherited = z.array(parameter).parse(parameters ?? []);
    return Object.entries(methods).map(([verb, value]) => {
      const op = operation.parse(value);
      const id = op.operationId;
      if (ids.has(id)) throw new Error(`Duplicate ${api} operation: ${id}`);
      ids.add(id);
      const method = verb.toUpperCase();
      const inputs = new Map([...inherited, ...op.parameters].map((p) => [`${p.in}:${p.name}`, p]));
      return {
        ...op,
        api,
        label: `${contract.info.title} · ${op.tags[0]}`,
        method,
        path: contract.servers[0].url + path,
        href: `/developers/api/${api}/${id}/`,
        title: op["x-refused"] ? `${op.summary}: ${method} ${path}` : op.summary,
        parameters: [...inputs.values()],
        grants: grants(contract, op.security ?? contract.security),
      };
    });
  });
}

export type Endpoint = ReturnType<typeof readOperations>[number];
