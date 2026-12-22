import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { currentRelease } from '../../src/lib/catalog'
import { normalizeBase } from '../../src/lib/config'
import { escapeHtml } from '../../src/lib/markdown'
import {
  formatBytesExact,
  formatBytesMiB,
  formatDateRu,
  packageDefinition,
  PACKAGE_DEFINITIONS,
} from '../../src/lib/presentation'
import type { Catalog, CompatibilityConfig, DistributionConfig, PackageKind } from '../../src/lib/types'

export type BookMeta = {
  origin: string
  base: string
  builtAt: string
}

function listFiles(dir: string): string[] {
  const out: string[] = []
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry)
    if (statSync(full).isDirectory()) out.push(...listFiles(full))
    else out.push(full)
  }
  return out
}

function escapeTable(value: string): string {
  return value.replaceAll('|', '\\|').replace(/\n+/g, ' ')
}

function unavailableSentence(kind: PackageKind, catalog: Catalog): string {
  const def = packageDefinition(kind)
  const slot = catalog.packages[kind]
  if (slot.state === 'ready') return ''
  if (slot.reason === 'paused') return 'Выдача файлов приостановлена.'
  if (catalog.currentId === null) return 'Публичных выпусков пока нет — файл появится после публикации.'
  switch (slot.reason) {
    case 'missing':
      return `Для этой версии пакет ${def.formatLabel} не опубликован.`
    case 'wrong-arch':
      return 'Сборка для x86-64 отсутствует.'
    case 'ambiguous':
      return `В выпуске несколько подходящих файлов ${def.formatLabel}; выбор не подтверждён.`
    case 'unverified':
      return `Файл ${def.formatLabel} не прошёл проверку целостности и не предлагается.`
  }
}

export function buildBookTokens(
  catalog: Catalog,
  meta: BookMeta,
  compat: CompatibilityConfig,
  distribution: DistributionConfig,
): Record<string, string> {
  const base = normalizeBase(meta.base)
  const release = currentRelease(catalog)
  const tokens: Record<string, string> = {}
  tokens.base = base
  tokens.site_origin = meta.origin
  tokens.guide_edition = compat.guideEdition
  tokens.guide_date_ru = formatDateRu(`${compat.guideDate}T00:00:00Z`)
  tokens.verified_version = compat.verifiedAppVersion
  tokens.guide_meta_line = `Редакция руководства ${compat.guideEdition} · ${tokens.guide_date_ru} · Проверено для briskmic ${compat.verifiedAppVersion}`

  tokens.release_status = release
    ? `Текущий стабильный выпуск — **${release.version}** от ${formatDateRu(release.publishedAt)} (UTC).`
    : catalog.paused
      ? 'Выдача файлов приостановлена; сведения о выпуске недоступны до возобновления.'
      : 'Публичных стабильных выпусков пока нет.'
  tokens.release_version = release?.version ?? '—'
  tokens.release_date_ru = release ? formatDateRu(release.publishedAt) : '—'
  tokens.release_tag = release?.tag ?? '—'
  tokens.release_url = release?.htmlUrl ?? ''
  tokens.release_notes_link = release ? `${base}changelog/v${release.version}/` : `${base}changelog/`

  for (const def of PACKAGE_DEFINITIONS) {
    const kind = def.kind
    const slot = catalog.packages[kind]
    const prefix = `pkg.${kind}`
    tokens[`${prefix}.title`] = def.title
    tokens[`${prefix}.format`] = def.formatLabel
    tokens[`${prefix}.arch`] = def.archLabel
    tokens[`${prefix}.guide_anchor`] = `#${def.anchor}`
    tokens[`${prefix}.site_link`] = `${base}#${def.anchor}`
    if (slot.state === 'ready') {
      tokens[`${prefix}.status_line`] =
        `Доступен файл \`${slot.name}\` (${slot.arch}, ${formatBytesExact(slot.bytes)}, ${formatBytesMiB(slot.bytes)}).`
      tokens[`${prefix}.filename`] = slot.name
      tokens[`${prefix}.size_mib`] = formatBytesMiB(slot.bytes)
      tokens[`${prefix}.size_bytes`] = formatBytesExact(slot.bytes)
      tokens[`${prefix}.sha256`] = slot.sha256
      let install = ''
      switch (kind) {
        case 'arch':
          install = `sudo pacman -U ./${slot.name}`
          break
        case 'deb':
          install = `sudo apt install ./${slot.name}`
          break
        case 'rpm':
          install = `sudo dnf install ./${slot.name}`
          break
        case 'appimage':
          install = `chmod u+x ./${slot.name}\n./${slot.name}`
          break
      }
      tokens[`${prefix}.install_block`] = `\`\`\`bash\n${install}\n\`\`\``
      tokens[`${prefix}.verify_block`] = `\`\`\`bash\nsha256sum ./${slot.name}\n\`\`\`\n\nОжидаемая сумма: \`${slot.sha256}\`.`
    } else {
      const sentence = unavailableSentence(kind, catalog)
      tokens[`${prefix}.status_line`] = sentence
      tokens[`${prefix}.filename`] = '—'
      tokens[`${prefix}.size_mib`] = '—'
      tokens[`${prefix}.size_bytes`] = '—'
      tokens[`${prefix}.sha256`] = '—'
      tokens[`${prefix}.install_block`] = `> ${sentence} Не используйте файл от другой версии или другого формата.`
      tokens[`${prefix}.verify_block`] = `> ${sentence} Команда проверки появится вместе с опубликованным файлом.`
    }
    let remove = ''
    switch (kind) {
      case 'arch':
        remove = 'sudo pacman -R briskmic'
        break
      case 'deb':
        remove = 'sudo apt remove briskmic'
        break
      case 'rpm':
        remove = 'sudo dnf remove briskmic'
        break
      case 'appimage':
        remove = slot.state === 'ready' ? `rm ./${slot.name}` : '# Закройте приложение и удалите файл AppImage, который запускали'
        break
    }
    tokens[`${prefix}.remove_block`] = `\`\`\`bash\n${remove}\n\`\`\``
  }

  const readyDef = PACKAGE_DEFINITIONS.find((def) => catalog.packages[def.kind].state === 'ready')
  if (readyDef) {
    const slot = catalog.packages[readyDef.kind]
    if (slot.state === 'ready') {
      tokens.checksum_example_block = [
        `Для примера возьмём файл \`${slot.name}\`:`,
        '',
        '```bash',
        `sha256sum ./${slot.name}`,
        '```',
        '',
        `Ожидаемая строка: \`${slot.sha256}\`. Сравните все 64 символа.`,
      ].join('\n')
      tokens.checksum_example_name = slot.name
    }
  } else {
    tokens.checksum_example_block =
      '> Публичных файлов для проверки пока нет. Когда выпуск появится, здесь будет пример с фактическим именем файла и его SHA-256.'
    tokens.checksum_example_name = '—'
  }

  const android = distribution.android
  if (catalog.paused) {
    tokens.android_status_block =
      'Публичная сборка для Android временно не выдаётся: загрузки приостановлены. Руководство по установке остаётся доступным.'
  } else if (android.status === 'available' && android.verified && android.url && android.source) {
    const apkName = android.url.split('/').pop() || 'briskmic.apk'
    tokens.android_status_block = `Публичная сборка для Android ${android.minAndroid}+ (${android.abi}) доступна из подтверждённого источника: [${apkName}](${android.url}) — ${android.source}.`
  } else {
    tokens.android_status_block =
      'Публичная сборка для Android пока недоступна. Для передачи звука нужны оба приложения; отладочные и неподписанные сборки не публикуются. Следите за разделом загрузок — подтверждённый источник появится там, когда будет готов к выпуску.'
  }

  tokens.compat_targets = compat.targetSystems.join('; ')
  const rows = compat.checks.map(
    (check) => `| ${escapeTable(check.system)} | ${escapeTable(check.status)} | ${escapeTable(check.detail)} |`,
  )
  tokens.compat_checks_table = ['| Система | Статус | Что известно |', '| --- | --- | --- |', ...rows].join('\n')

  return tokens
}

const FOOTER_ANCHORS: Record<string, string> = {
  'install/arch.md': 'arch',
  'install/deb.md': 'deb',
  'install/rpm.md': 'rpm',
  'install/appimage.md': 'appimage',
  'install/android.md': 'android',
}

export function prepareBook(options: {
  projectRoot: string
  generatedDir: string
  catalog: Catalog
  meta: BookMeta
  compat: CompatibilityConfig
  distribution: DistributionConfig
}): string {
  const { projectRoot, generatedDir, catalog, meta, compat, distribution } = options
  const sourceDir = resolve(projectRoot, 'docs/book')
  const bookDir = resolve(generatedDir, 'book')
  if (!existsSync(resolve(sourceDir, 'book.toml'))) throw new Error('Не найден docs/book/book.toml')
  rmSync(bookDir, { recursive: true, force: true })
  mkdirSync(bookDir, { recursive: true })
  cpSync(resolve(sourceDir, 'book.toml'), resolve(bookDir, 'book.toml'))
  cpSync(resolve(sourceDir, 'src'), resolve(bookDir, 'src'), { recursive: true })
  cpSync(resolve(sourceDir, 'theme'), resolve(bookDir, 'theme'), { recursive: true })

  const base = normalizeBase(meta.base)
  const tokens = buildBookTokens(catalog, meta, compat, distribution)
  const tokenPattern = /\{\{([a-zA-Z0-9_.-]+)\}\}/g
  const srcFiles = listFiles(resolve(bookDir, 'src')).filter((file) => file.endsWith('.md'))
  if (!srcFiles.some((file) => file.endsWith('SUMMARY.md'))) throw new Error('В книге нет SUMMARY.md')
  const missing: string[] = []
  for (const file of srcFiles) {
    if (file.endsWith('SUMMARY.md')) continue
    let content = readFileSync(file, 'utf8')
    content = content.replace(tokenPattern, (_match, name: string) => {
      if (Object.hasOwn(tokens, name)) return tokens[name] as string
      missing.push(`${relative(bookDir, file)}: {{${name}}}`)
      return `{{${name}}}`
    })
    const relativePath = relative(resolve(bookDir, 'src'), file).replaceAll('\\', '/')
    const anchor = FOOTER_ANCHORS[relativePath] ?? 'download'
    const depth = relativePath.split('/').length - 1
    const tocRelative = `${'../'.repeat(depth)}toc.html`
    content = content.trimEnd() + `\n\n---\n\n[К загрузкам](${base}#${anchor}) · [На сайт briskmic](${base}) · [Оглавление](${tocRelative})\n`
    writeFileSync(file, content, 'utf8')
  }
  if (missing.length > 0) throw new Error(`Неизвестные токены в книге:\n${missing.join('\n')}`)

  const indexPath = resolve(bookDir, 'theme/index.hbs')
  if (!existsSync(indexPath)) throw new Error('Не найден docs/book/theme/index.hbs')
  let index = readFileSync(indexPath, 'utf8')
  index = index
    .replaceAll('__BRISKMIC_BASE__', escapeHtml(base))
    .replaceAll('__GUIDE_META__', escapeHtml(tokens.guide_meta_line as string))
    .replaceAll('__SEARCH_BASE__', JSON.stringify(base).slice(1, -1))
  if (index.includes('__BRISKMIC_BASE__') || index.includes('__GUIDE_META__') || index.includes('__SEARCH_BASE__')) {
    throw new Error('Не удалось подставить значения в theme/index.hbs')
  }
  writeFileSync(indexPath, index, 'utf8')

  // Проверяем, что ни в одном файле книги не осталось неизвестных токенов.
  for (const file of listFiles(resolve(bookDir, 'src'))) {
    if (!file.endsWith('.md')) continue
    const text = readFileSync(file, 'utf8')
    const leftover = text.match(/\{\{[a-zA-Z0-9_.-]+\}\}/)
    if (leftover) throw new Error(`В книге остался токен ${leftover[0]} в ${relative(bookDir, file)}`)
  }
  return bookDir
}

export function bookChapterOutputs(projectRoot: string): string[] {
  const srcDir = resolve(projectRoot, 'docs/book/src')
  return listFiles(srcDir)
    .filter((file) => file.endsWith('.md') && !file.endsWith('SUMMARY.md'))
    .map((file) => relative(srcDir, file).replaceAll('\\', '/').replace(/\.md$/, '.html'))
    .sort()
}

export function readSummaryOrder(projectRoot: string): string[] {
  const summaryPath = resolve(projectRoot, 'docs/book/src/SUMMARY.md')
  const summary = readFileSync(summaryPath, 'utf8')
  const links: string[] = []
  for (const line of summary.split('\n')) {
    const match = /^\s*[-*]?\s*\[[^\]]+\]\(([^)]+\.md)\)/.exec(line)
    if (match?.[1]) links.push(match[1].replace(/\.md$/, '.html'))
  }
  return links
}

export function ensureDir(path: string): void {
  mkdirSync(dirname(path), { recursive: true })
}
