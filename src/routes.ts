import { type Route, primaryMethod } from './manifest.js'

/** The helpers every generated route module imports. */
export const RUNTIME = `/** A parameter's value, or a model to read it from, by its route key: \`users.show({ user })\`. */
export type RouteParameter<TKey extends string = 'id'> = string | number | ({ [K in TKey]: string | number } & Record<string, unknown>)

export type RouteQuery = Record<string, string | number | boolean | null | undefined | Array<string | number>>

export type RouteOptions = {
  query?: RouteQuery
  /** Merge \`query\` into the current page's query string instead of replacing it. */
  mergeQuery?: RouteQuery
}

export type Method = 'get' | 'post' | 'put' | 'patch' | 'delete' | 'options'

export type RouteDefinition<TMethod extends Method = Method> = {
  url: string
  method: TMethod
}

export type UrlDefinition = {
  url: string
  domain?: string
  /** The field each parameter reads from a model passed in its place, when it isn't \`id\`. */
  keys?: Record<string, string>
}

type Parameters = Record<string, string | number | Record<string, unknown> | null | undefined>

export function buildUrl(definition: UrlDefinition, parameters: Parameters = {}, options: RouteOptions = {}): string {
  const path = withQuery(substitute(definition.url, definition, parameters).replace(/\\/{2,}/g, '/').replace(/(.)\\/$/, '$1'), options)

  return definition.domain ? \`//\${substitute(definition.domain, definition, parameters)}\${path}\` : path
}

function substitute(pattern: string, definition: UrlDefinition, parameters: Parameters): string {
  return pattern.replace(/\\{(\\*?)([^}?:]+)(?::[^}?]+)?(\\??)\\}/g, (_, wildcard: string, name: string, optional: string) => {
    const parameter = parameters[name]
    const key = definition.keys?.[name] ?? 'id'
    const value = typeof parameter === 'object' && parameter !== null ? (parameter as Record<string, unknown>)[key] : parameter

    if (value === undefined || value === null) {
      if (optional) return ''
      throw new Error(
        typeof parameter === 'object' && parameter !== null
          ? \`Route parameter \\\`\${name}\\\` for \\\`\${definition.url}\\\` has no \\\`\${key}\\\`.\`
          : \`Missing route parameter \\\`\${name}\\\` for \\\`\${definition.url}\\\`.\`,
      )
    }

    return wildcard ? String(value).split('/').map(encodeURIComponent).join('/') : encodeURIComponent(String(value))
  })
}

function withQuery(path: string, { query, mergeQuery }: RouteOptions): string {
  const search = new URLSearchParams()

  if (mergeQuery && typeof window !== 'undefined') {
    new URLSearchParams(window.location.search).forEach((value, key) => search.set(key, value))
  }

  for (const [key, value] of Object.entries({ ...query, ...mergeQuery })) {
    search.delete(key)
    search.delete(\`\${key}[]\`)

    if (value === undefined || value === null) continue

    if (Array.isArray(value)) {
      value.forEach((item) => search.append(\`\${key}[]\`, String(item)))
    } else {
      search.set(key, typeof value === 'boolean' ? (value ? '1' : '0') : String(value))
    }
  }

  const string = search.toString()

  return string ? \`\${path}?\${string}\` : path
}
`

const RESERVED = new Set(
  'break case catch class const continue debugger default delete do else enum export extends false finally for function if import in instanceof new null return super switch this throw true try typeof var void while with yield let static implements interface package private protected public await'.split(
    ' ',
  ),
)

/** The identifier a handler is exported as, with a trailing `_` for names JavaScript reserves, such as `delete`. */
export function exportName(name: string): string {
  const identifier = name.replace(/[^A-Za-z0-9_$]/g, '_')

  return RESERVED.has(identifier) ? `${identifier}_` : identifier
}

/** One route as a callable that returns `{ url, method }`, which Inertia's `<Link>`, `<Form>`, and `router` accept. */
export function renderRoute(route: Route, handler: string): string {
  const name = exportName(handler)
  const method = primaryMethod(route)
  const methods = route.methods.map((method) => method.toLowerCase())
  const uri = JSON.stringify(route.uri)
  const domain = route.domain ? JSON.stringify(route.domain) : undefined
  const hasParameters = route.parameters.length > 0
  const allOptional = route.parameters.every((parameter) => parameter.optional)
  const parameterType = (p: Route['parameters'][number]) =>
    p.wildcard ? 'string | number' : p.key && p.key !== 'id' ? `RouteParameter<${JSON.stringify(p.key)}>` : 'RouteParameter'
  const argsType = `{ ${route.parameters.map((p) => `${JSON.stringify(p.name)}${p.optional ? '?' : ''}: ${parameterType(p)}`).join('; ')} }`
  const keys = Object.fromEntries(route.parameters.filter((p) => p.key && p.key !== 'id' && !p.wildcard).map((p) => [p.name, p.key]))
  const extra = [domain ? `domain: ${domain}` : '', Object.keys(keys).length ? `keys: ${JSON.stringify(keys)}` : ''].filter(Boolean)
  const args = hasParameters ? `args${allOptional ? '?' : ''}: ${argsType}, ` : ''
  const call = hasParameters ? 'args, options' : 'options'
  // Inertia never sends `HEAD`, and `ANY` already falls back to the default call.
  const verbs = methods
    .filter((verb) => verb !== 'any' && verb !== 'head')
    .map(
      (verb) =>
        `  ${verb}: (${args}options?: RouteOptions): RouteDefinition<${JSON.stringify(verb)}> => ({ url: ${name}.url(${call}), method: ${JSON.stringify(verb)} }),`,
    )

  return [
    `/**`,
    ` * \`${route.methods.join('|')} ${route.uri}\``,
    ` * @see ${route.handler}`,
    ` */`,
    `export const ${name} = Object.assign(`,
    `  (${args}options?: RouteOptions): RouteDefinition<${JSON.stringify(method)}> => ({ url: ${name}.url(${call}), method: ${JSON.stringify(method)} }),`,
    `  {`,
    `    definition: { methods: ${JSON.stringify(methods)}, url: ${uri}${extra.map((entry) => `, ${entry}`).join('')} } as const,`,
    `    url: (${args}options?: RouteOptions): string => buildUrl(${name}.definition, ${hasParameters ? 'args' : '{}'}, options),`,
    ...verbs.map((verb) => `  ${verb}`),
    `  },`,
    `)`,
  ].join('\n')
}

/** Splits a route's name into its module path and handler, such as `['users', 'posts', 'index']`. */
export type RouteNamer = (route: Route) => Array<string>

export const defaultRouteName: RouteNamer = (route) => route.name.split('.')

export type ModuleRoute = { route: Route; handler: string }

/** Routes grouped by module path, such as `users/posts` for `['users', 'posts', 'index']`. */
export function groupByModule(routes: Array<Route>, name: RouteNamer = defaultRouteName): Map<string, Array<ModuleRoute>> {
  const modules = new Map<string, Array<ModuleRoute>>()

  for (const route of routes) {
    const segments = name(route).filter(Boolean)
    const handler = segments.at(-1) ?? 'route'
    const module = segments.length > 1 ? segments.slice(0, -1).join('/') : 'root'
    const handlers = modules.get(module) ?? []

    // Two routes on one handler (such as `GET` and `PUT` sharing `update`) export the first one only.
    if (!handlers.some((existing) => existing.handler === handler)) {
      handlers.push({ route, handler })
    }

    modules.set(module, handlers)
  }

  return modules
}
