/** A parameter's value, or a model to read it from, by its route key: `users.show({ user })`. */
export type RouteParameter<TKey extends string = 'id'> = string | number | ({ [K in TKey]: string | number } & Record<string, unknown>)

export type RouteQuery = Record<string, string | number | boolean | null | undefined | Array<string | number>>

export type RouteOptions = {
  query?: RouteQuery
  /** Merge `query` into the current page's query string instead of replacing it. */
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
  /** The field each parameter reads from a model passed in its place, when it isn't `id`. */
  keys?: Record<string, string>
}

type Parameters = Record<string, string | number | Record<string, unknown> | null | undefined>

export function buildUrl(definition: UrlDefinition, parameters: Parameters = {}, options: RouteOptions = {}): string {
  const path = withQuery(substitute(definition.url, definition, parameters).replace(/\/{2,}/g, '/').replace(/(.)\/$/, '$1'), options)

  return definition.domain ? `//${substitute(definition.domain, definition, parameters)}${path}` : path
}

function substitute(pattern: string, definition: UrlDefinition, parameters: Parameters): string {
  return pattern.replace(/\{(\*?)([^}?:]+)(?::[^}?]+)?(\??)\}/g, (_, wildcard: string, name: string, optional: string) => {
    const parameter = parameters[name]
    const key = definition.keys?.[name] ?? 'id'
    const value = typeof parameter === 'object' && parameter !== null ? (parameter as Record<string, unknown>)[key] : parameter

    if (value === undefined || value === null) {
      if (optional) return ''
      throw new Error(
        typeof parameter === 'object' && parameter !== null
          ? `Route parameter \`${name}\` for \`${definition.url}\` has no \`${key}\`.`
          : `Missing route parameter \`${name}\` for \`${definition.url}\`.`,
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
    search.delete(`${key}[]`)

    if (value === undefined || value === null) continue

    if (Array.isArray(value)) {
      value.forEach((item) => search.append(`${key}[]`, String(item)))
    } else {
      search.set(key, typeof value === 'boolean' ? (value ? '1' : '0') : String(value))
    }
  }

  const string = search.toString()

  return string ? `${path}?${string}` : path
}
