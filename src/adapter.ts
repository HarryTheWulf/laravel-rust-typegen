import { readFile } from 'node:fs/promises'

import { type AdapterOasOptions, adapterOas } from '@kubb/adapter-oas'
import { type AdapterFactoryOptions, defineExtension } from 'kubb/kit'

import { parseManifest, toOpenApi } from './manifest.js'

export type AdapterLaravelRustOptions = {
  /** Options for `@kubb/adapter-oas`, which builds the AST from the OpenAPI document the manifest describes. */
  oas?: AdapterOasOptions
}

export type AdapterLaravelRust = AdapterFactoryOptions<
  'laravel-rust',
  AdapterLaravelRustOptions,
  Required<AdapterLaravelRustOptions>,
  Record<string, unknown>
>

/**
 * Reads the manifest `typegen:generate` writes and hands Kubb the same AST an OpenAPI document
 * would, so `@kubb/plugin-ts`, `@kubb/plugin-zod`, and the other official plugins work unchanged.
 *
 * @example
 * ```ts
 * export default defineConfig({
 *   input: './storage/typegen/manifest.json',
 *   output: { path: './resources/js/generated' },
 *   adapter: adapterLaravelRust(),
 *   plugins: [pluginTs(), pluginLaravelRust()],
 * })
 * ```
 */
export const adapterLaravelRust = defineExtension<AdapterLaravelRust>({
  kind: 'adapter',
  meta: { name: 'laravel-rust' },
  setup: (options) => ({ oas: options.oas ?? {} }),
  build(options) {
    const oas = adapterOas(options.oas)

    return {
      document: null,
      async parse(source, parseOptions) {
        const raw = source.type === 'path' ? await readFile(source.path, 'utf8') : source.data
        const document = toOpenApi(parseManifest(raw))
        const result = await oas.parse({ type: 'data', data: document }, parseOptions)

        return { ...result, document, sources: source.type === 'path' ? [source.path] : [] }
      },
      async validate(input, validateOptions) {
        try {
          parseManifest(await readFile(input, 'utf8'))
        } catch (error) {
          if (validateOptions?.throwOnError) {
            throw error
          }
        }
      },
      settle: () => oas.settle?.() ?? Promise.resolve(),
    }
  },
})
