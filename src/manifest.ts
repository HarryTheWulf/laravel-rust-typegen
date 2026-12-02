/**
 * The manifest `typegen:generate` writes: routes, Inertia pages, and the JSON Schemas of their props.
 */
export type Manifest = {
  version: number
  routes: Array<Route>
  /** Page component names mapped to the schema of their props. */
  pages: Record<string, string>
  /** The schema of the props every page shares. */
  shared: string | null
  /** Broadcast event names mapped to the schema of their payload. */
  events?: Record<string, string>
  /** The private and presence channels registered with `typegen::channels!`. */
  channels?: Array<Channel>
  /** JSON Schema 2020-12 definitions, referenced as `#/$defs/{name}`. */
  schemas: Record<string, JsonSchema>
}

export type Route = {
  /** The handler path relative to the handlers module, such as `users.show`. */
  name: string
  handler: string
  methods: Array<string>
  uri: string
  domain: string | null
  /** The domain's parameters, then the URI's. */
  parameters: Array<Parameter>
}

export type Channel = {
  /** Such as `orders.{order}`. */
  pattern: string
  kind: 'private' | 'presence'
  parameters: Array<string>
}

export type Parameter = {
  name: string
  optional: boolean
  wildcard: boolean
  /** The field a model passed in its place is read from, such as `slug` for `{post:slug}`. */
  key?: string | null
}

type JsonSchema = Record<string, unknown>

/** The vendor extension the adapter stores pages and routes under, read back by `pluginLaravelRust`. */
export const EXTENSION = 'x-laravel-rust'

export type ManifestExtension = Pick<Manifest, 'routes' | 'pages' | 'shared'> & {
  events: Record<string, string>
  channels: Array<Channel>
  /** Schemas that are a set of string values, mapped to those values. */
  enums: Record<string, Array<string>>
}

const SUPPORTED_VERSION = 1

export function parseManifest(input: unknown): Manifest {
  const manifest = (typeof input === 'string' ? JSON.parse(input) : input) as Partial<Manifest> | null

  if (!manifest || typeof manifest !== 'object' || !Array.isArray(manifest.routes) || !manifest.schemas) {
    throw new Error('Not a laravel-rust-typegen manifest. Generate one with `laravel typegen:generate`.')
  }

  if (manifest.version !== SUPPORTED_VERSION) {
    throw new Error(
      `Unsupported typegen manifest version ${manifest.version}. This adapter reads version ${SUPPORTED_VERSION}; update laravel-rust-typegen and kubb-adapter-laravel-rust together.`,
    )
  }

  return manifest as Manifest
}

/**
 * Describe the manifest as an OpenAPI 3.1 document, whose schema dialect is the JSON Schema 2020-12 the
 * manifest already uses, so `@kubb/adapter-oas` can build the AST every Kubb plugin understands.
 */
export function toOpenApi(manifest: Manifest): Record<string, unknown> {
  const extension: ManifestExtension = {
    routes: manifest.routes,
    pages: manifest.pages,
    shared: manifest.shared,
    events: manifest.events ?? {},
    channels: manifest.channels ?? [],
    enums: enums(manifest.schemas),
  }

  return {
    openapi: '3.1.0',
    info: { title: 'Laravel for Rust', version: String(manifest.version) },
    [EXTENSION]: extension,
    paths: paths(manifest.routes),
    components: { schemas: rewriteRefs(manifest.schemas) },
  }
}

function paths(routes: Array<Route>): Record<string, Record<string, unknown>> {
  const paths: Record<string, Record<string, unknown>> = {}

  for (const route of routes) {
    const uri = openApiPath(route.uri)
    const path = (paths[uri] ??= {})
    const method = primaryMethod(route)

    // OpenAPI keeps one operation per path and method, so a second handler on the same pair is left out.
    if (path[method]) {
      continue
    }

    path[method] = {
      operationId: route.name,
      description: `Handled by \`${route.handler}\`.`,
      // A domain parameter has no place in an OpenAPI path.
      parameters: route.parameters.filter((parameter) => uri.includes(`{${parameter.name}}`)).map((parameter) => ({
        name: parameter.name,
        in: 'path',
        required: true,
        schema: { type: 'string' },
      })),
      responses: { default: { description: 'The handler response.' } },
    }
  }

  return paths
}

/** The string values of each schema that is nothing but a set of them, as a unit enum serializes. */
function enums(schemas: Record<string, JsonSchema>): Record<string, Array<string>> {
  const enums: Record<string, Array<string>> = {}

  for (const [name, schema] of Object.entries(schemas)) {
    const values = Array.isArray(schema.enum)
      ? schema.enum
      : Array.isArray(schema.oneOf)
        ? (schema.oneOf as Array<JsonSchema>).map((variant) => variant.const)
        : undefined

    if (values?.length && values.every((value) => typeof value === 'string')) {
      enums[name] = values
    }
  }

  return enums
}

/** OpenAPI has no optional, wildcard, or keyed path parameters, so `{*path}`, `{page?}`, and `{post:slug}` become `{path}`, `{page}`, and `{post}`. */
function openApiPath(uri: string): string {
  return uri.replace(/\{\*?([^}?:]+)(?::[^}?]+)?\??\}/g, '{$1}')
}

/** The method a client should send: `GET` over its implicit `HEAD`, and `GET` for a route that accepts any method. */
export function primaryMethod(route: Route): string {
  const method = route.methods.find((method) => method !== 'HEAD') ?? route.methods[0] ?? 'GET'

  return method === 'ANY' ? 'get' : method.toLowerCase()
}

/** Formats OpenAPI knows. schemars adds Rust ones such as `uint16`, which carry nothing TypeScript can use. */
const FORMATS = new Set(['int32', 'int64', 'float', 'double', 'date', 'date-time', 'time', 'uuid', 'email', 'uri', 'url', 'ipv4', 'ipv6', 'binary', 'byte'])

function rewriteRefs<T>(value: T): T {
  if (Array.isArray(value)) {
    return value.map(rewriteRefs) as T
  }

  if (value && typeof value === 'object') {
    return Object.fromEntries(
      Object.entries(value)
        .filter(([key, child]) => key !== 'format' || typeof child !== 'string' || FORMATS.has(child))
        .map(([key, child]) => [
          key,
          key === '$ref' && typeof child === 'string' ? child.replace(/^#\/\$defs\//, '#/components/schemas/') : rewriteRefs(child),
        ]),
    ) as T
  }

  return value
}
