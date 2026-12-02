import { exec } from 'node:child_process'
import { promisify } from 'node:util'

import type { Plugin } from 'vite'

const run = promisify(exec)

export type TypegenViteOptions = {
  /** Writes the manifest. Set to `false` to only run Kubb, such as in CI where the manifest is committed. */
  command?: string | false
  /** Runs Kubb against the manifest. */
  kubb?: string
  /** Rust sources that regenerate the types when they change during `vite dev`. */
  patterns?: Array<string>
  /** Milliseconds to wait after the last change before regenerating. */
  delay?: number
}

/**
 * Regenerates the routes and page types when Vite starts and whenever a Rust file changes.
 */
export function typegen(options: TypegenViteOptions = {}): Plugin {
  const command = options.command ?? 'cargo run --quiet -- typegen:generate'
  const kubb = options.kubb ?? 'npx kubb generate'
  const patterns = options.patterns ?? ['src/**/*.rs']
  const delay = options.delay ?? 300

  let running: Promise<void> | null = null
  let queued = false
  let timer: NodeJS.Timeout | undefined

  const generate = async (log: (message: string) => void): Promise<void> => {
    if (running) {
      queued = true
      return running
    }

    running = (async () => {
      try {
        if (command) await run(command)
        await run(kubb)
        log('typegen: types regenerated')
      } catch (error) {
        const { stderr, message } = error as { stderr?: string; message: string }
        log(`typegen failed: ${stderr?.trim() || message}`)
      } finally {
        running = null
      }
    })()

    await running

    if (queued) {
      queued = false
      await generate(log)
    }
  }

  return {
    name: 'laravel-rust-typegen',
    enforce: 'pre',
    async buildStart() {
      await generate((message) => this.info(message))
    },
    configureServer(server) {
      server.watcher.add(patterns)
      server.watcher.on('change', (file) => {
        if (!file.endsWith('.rs')) return

        clearTimeout(timer)
        timer = setTimeout(() => void generate((message) => server.config.logger.info(message, { timestamp: true })), delay)
      })
    },
  }
}
