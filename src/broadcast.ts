import type { Channel } from './manifest.js'
import { exportName } from './routes.js'

type ChannelNode = {
  /** The channel this node names, as a template literal. */
  leaf?: string
  literals: Map<string, ChannelNode>
  parameter?: { name: string; node: ChannelNode }
}

const node = (): ChannelNode => ({ literals: new Map() })

/** The name Echo listens for: a name with dots needs a leading dot, or Echo reads it as a namespace. */
export function listenName(event: string): string {
  return event.includes('.') ? `.${event}` : event
}

/** Each channel as a template literal type, such as `` `orders.${string | number}` ``. */
export function channelType(channel: Channel): string {
  const parts = channel.pattern.split(/\{[^}]+\}/)

  return parts.length === 1 ? JSON.stringify(channel.pattern) : `\`${parts.map(escapeTemplate).join('${string | number}')}\``
}

/**
 * Channels as a tree of their dotted segments, with a function at each parameter:
 * `orders.{order}.items` becomes `channels.orders(order).items`. A channel whose segments clash with an earlier
 * one, such as `orders` next to `orders.{order}`, is left out and returned in `skipped`.
 */
export function channelTree(channels: Array<Channel>): { source: string; skipped: Array<string> } {
  const root = node()
  const skipped: Array<string> = []

  for (const channel of channels) {
    if (!insert(root, channel.pattern)) {
      skipped.push(channel.pattern)
    }
  }

  return { source: render(root, '', []), skipped }
}

function insert(root: ChannelNode, pattern: string): boolean {
  let current = root
  let template = ''
  let parameters = 0

  for (const [index, segment] of pattern.split('.').entries()) {
    const separator = index === 0 ? '' : '.'
    const parameter = /^\{([^}]+)\}$/.exec(segment)?.[1]

    if (parameter) {
      if (current.leaf || current.literals.size || (current.parameter && current.parameter.name !== parameter)) {
        return false
      }

      current.parameter ??= { name: parameter, node: node() }
      // Rendering swaps each marker for the variable of the function it sits in.
      template += `${separator}\${\0${parameters++}}`
      current = current.parameter.node
    } else {
      if (current.leaf || current.parameter) {
        return false
      }

      const next = current.literals.get(segment) ?? node()
      current.literals.set(segment, next)
      template += escapeTemplate(separator + segment)
      current = next
    }
  }

  if (current.leaf || current.literals.size || current.parameter) {
    return false
  }

  current.leaf = template
  return true
}

function render(current: ChannelNode, indent: string, variables: Array<string>): string {
  if (current.leaf !== undefined) {
    return `\`${current.leaf.replace(/\0(\d+)/g, (_, index: string) => variables[Number(index)]!)}\` as const`
  }

  if (current.parameter) {
    const { name, node: child } = current.parameter
    let variable = exportName(name)

    for (let suffix = 2; variables.includes(variable); suffix++) {
      variable = `${exportName(name)}${suffix}`
    }

    const body = render(child, indent, [...variables, variable])

    return `(${variable}: string | number) => ${body.startsWith('{') ? `(${body})` : body}`
  }

  const inner = `${indent}  `
  const entries = [...current.literals].map(([key, child]) => `${inner}${propertyKey(key)}: ${render(child, inner, variables)},`)

  return `{\n${entries.join('\n')}\n${indent}}`
}

export function propertyKey(key: string): string {
  return /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(key) ? key : JSON.stringify(key)
}

function escapeTemplate(text: string): string {
  return text.replace(/[`\\]/g, '\\$&').replace(/\$\{/g, '\\${')
}
