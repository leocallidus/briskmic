import { spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { resolve } from 'node:path'
import { DIST_DIR, GENERATED_DIR, SITE_ROOT } from './lib/build-env'

function run(command: string, args: string[]): void {
  const result = spawnSync(command, args, { cwd: SITE_ROOT, stdio: 'inherit', shell: false })
  if (result.status !== 0) process.exit(result.status ?? 1)
}

function localBin(name: string): string {
  return resolve(SITE_ROOT, 'node_modules/.bin', name)
}

if (!existsSync(DIST_DIR) || !existsSync(resolve(GENERATED_DIR, 'build-meta.json'))) {
  console.log('[dev] собираю демонстрационную версию с синтетическими данными')
  run(localBin('tsx'), ['scripts/build.ts', '--mode', 'fixture'])
  run(localBin('tsx'), ['scripts/verify.ts'])
}
run(localBin('tsx'), ['scripts/preview.ts'])
