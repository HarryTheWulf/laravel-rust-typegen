import { exec } from 'node:child_process'
import { promisify } from 'node:util'

import type { Plugin } from 'vite'

const run = promisify(exec)

export type TypegenViteOptions = {
  /** Writes the TypeScript. */
  command?: string
  /** Rust sources that regenerate the types when they change during `vite dev`. */
  patterns?: Array<string>
  /** Milliseconds to wait after the last change before regenerating. */
  delay?: number
}

/**
 * Runs `typegen:generate` when Vite starts and whenever a Rust file changes during `vite dev`.
 */
export function typegen(options: TypegenViteOptions = {}): Plugin {
  const command = options.command ?? 'cargo run --quiet -- typegen:generate'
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
        const { stdout } = await run(command)
        log(`typegen: ${stdout.trim().split('\n').at(-1) ?? 'types regenerated'}`)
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
