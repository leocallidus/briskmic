import {
  CatalogError,
  type Catalog,
  type PackageKind,
  type PackageSlot,
  type PackageUnavailableReason,
  type ReleaseNote,
} from './types'

export type RawAsset = {
  id?: unknown
  name?: unknown
  state?: unknown
  size?: unknown
  browser_download_url?: unknown
  digest?: unknown
}

export type RawRelease = {
  id?: unknown
  tag_name?: unknown
  name?: unknown
  draft?: unknown
  prerelease?: unknown
  published_at?: unknown
  html_url?: unknown
  body?: unknown
  assets?: unknown
}

export type NormalizeInput = {
  origin: 'github' | 'fixture'
  repository: string
  releases: unknown[]
  assetsByRelease: Map<number, RawAsset[]>
  /** Text contents of checksum files in the release, keyed by release id then file name. */
  checksumFiles?: Map<number, Map<string, string>>
  pinnedVersion?: string | null
}

export type ParsedVersion = {
  version: string
  major: number
  minor: number
  patch: number
}

export const PACKAGE_KINDS: readonly PackageKind[] = ['arch', 'deb', 'rpm', 'appimage']

const STABLE_TAG = /^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/
const CHECKSUM_LINE = /^([0-9a-fA-F]{64})[ \t]+\*?(.+)$/

export function parseStableTag(tag: unknown): ParsedVersion | null {
  if (typeof tag !== 'string') return null
  const match = STABLE_TAG.exec(tag)
  if (!match) return null
  const major = Number(match[1])
  const minor = Number(match[2])
  const patch = Number(match[3])
  if (!Number.isSafeInteger(major) || !Number.isSafeInteger(minor) || !Number.isSafeInteger(patch)) return null
  return { version: `${major}.${minor}.${patch}`, major, minor, patch }
}

export function compareVersions(a: ParsedVersion, b: ParsedVersion): number {
  if (a.major !== b.major) return a.major - b.major
  if (a.minor !== b.minor) return a.minor - b.minor
  return a.patch - b.patch
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

export function packageNamePattern(kind: PackageKind, version: string): RegExp {
  const v = escapeRegExp(version)
  switch (kind) {
    case 'arch':
      return new RegExp(`^briskmic-${v}-([1-9]\\d*)-x86_64\\.pkg\\.tar\\.zst$`)
    case 'deb':
      return new RegExp(`^briskmic_${v}-([1-9]\\d*)_amd64\\.deb$`)
    case 'rpm':
      return new RegExp(`^briskmic-${v}-([1-9]\\d*)(\\.fc\\d+)?\\.x86_64\\.rpm$`)
    case 'appimage':
      return new RegExp(`^briskmic-${v}-x86_64\\.AppImage$`)
  }
}

function wrongArchPattern(kind: PackageKind, version: string): RegExp {
  const v = escapeRegExp(version)
  switch (kind) {
    case 'arch':
      return new RegExp(`^briskmic-${v}-[1-9]\\d*-(aarch64|arm64|i686|armv7h)\\.pkg\\.tar\\.zst$`)
    case 'deb':
      return new RegExp(`^briskmic_${v}-[1-9]\\d*_(arm64|armhf|i386|ppc64el|riscv64)\\.deb$`)
    case 'rpm':
      return new RegExp(`^briskmic-${v}-[1-9]\\d*(\\.fc\\d+)?\\.(aarch64|armhfp|i686|ppc64le|s390x|noarch)\\.rpm$`)
    case 'appimage':
      return new RegExp(`^briskmic-${v}-(aarch64|arm64|armhf|i686)\\.AppImage$`)
  }
}

function isSafeAssetName(name: string): boolean {
  return /^[A-Za-z0-9._+-]+$/.test(name) && name.length <= 180 && !name.startsWith('.')
}

/**
 * Validates browser_download_url for a GitHub release asset. Returns an error string or null.
 */
export function validateAssetUrl(rawUrl: unknown, repository: string, tag: string, name: string): string | null {
  if (typeof rawUrl !== 'string' || !rawUrl || rawUrl.length > 2000) return 'URL отсутствует или слишком длинный'
  if (!isSafeAssetName(name)) return 'недопустимое имя файла'
  let url: URL
  try {
    url = new URL(rawUrl)
  } catch {
    return 'URL не разбирается'
  }
  if (url.protocol !== 'https:') return 'URL не HTTPS'
  if (url.hostname !== 'github.com') return 'URL ведёт не на github.com'
  if (url.port && url.port !== '443') return 'URL содержит нестандартный порт'
  if (url.username || url.password) return 'URL содержит логин или пароль'
  if (url.search || url.hash) return 'URL содержит неожиданные параметры или якорь'
  const rawPath = rawUrl.slice(rawUrl.indexOf('://') + 3 + url.host.length)
  if (/%2f|%5c|%00/i.test(rawPath) || rawPath.includes('\\') || rawPath.split('/').some((s) => s === '..' || s === '.'))
    return 'URL содержит закодированные или недопустимые сегменты'
  if (rawPath.includes('%') && !isSafeAssetName(name) && !name.includes('%')) return 'URL содержит неожиданные кодирования'
  const parts = url.pathname.split('/').filter(Boolean)
  if (parts.length !== 6) return 'URL не соответствует пути releases/download/tag/name'
  const [owner, repo, releases, download, urlTag, fileName] = parts
  const [ownerExpected, repoExpected] = repository.split('/')
  if (!ownerExpected || !repoExpected) return 'не задан репозиторий'
  if ((owner ?? '').toLowerCase() !== ownerExpected.toLowerCase()) return 'URL относится к другому владельцу'
  if ((repo ?? '').toLowerCase() !== repoExpected.toLowerCase()) return 'URL относится к другому репозиторию'
  if (releases !== 'releases' || download !== 'download') return 'URL не является ссылкой на файл выпуска'
  if (urlTag !== tag) return 'URL относится к другому тегу'
  if (fileName !== name) return 'URL относится к другому имени файла'
  return null
}

export function validateReleaseHtmlUrl(rawUrl: unknown, repository: string, tag: string): string | null {
  if (typeof rawUrl !== 'string' || !rawUrl || rawUrl.length > 2000) return 'html_url отсутствует'
  let url: URL
  try {
    url = new URL(rawUrl)
  } catch {
    return 'html_url не разбирается'
  }
  if (url.protocol !== 'https:' || url.hostname !== 'github.com' || url.port || url.username || url.password || url.search || url.hash)
    return 'html_url имеет недопустимый адрес'
  const parts = url.pathname.split('/').filter(Boolean)
  const [ownerExpected, repoExpected] = repository.split('/')
  if (parts.length !== 5) return 'html_url не указывает на страницу тега'
  if ((parts[0] ?? '').toLowerCase() !== (ownerExpected ?? '').toLowerCase()) return 'html_url: другой владелец'
  if ((parts[1] ?? '').toLowerCase() !== (repoExpected ?? '').toLowerCase()) return 'html_url: другой репозиторий'
  if (parts[2] !== 'releases' || parts[3] !== 'tag' || parts[4] !== tag) return 'html_url: другой тег или путь'
  return null
}

export type ChecksumResult =
  | { ok: true; sha256: string }
  | { ok: false; error: string }

export function parseChecksumFile(content: string, fileName: string, targetName: string): ChecksumResult {
  const lines = content.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').split('\n').map((line) => line.trim()).filter(Boolean)
  if (fileName.endsWith('.sha256')) {
    const expectedName = fileName.slice(0, -'.sha256'.length)
    if (expectedName !== targetName) return { ok: false, error: 'файл суммы относится к другому имени' }
    if (lines.length === 1 && /^[0-9a-fA-F]{64}$/.test(lines[0] ?? '')) {
      return { ok: true, sha256: (lines[0] ?? '').toLowerCase() }
    }
  }
  const matches: string[] = []
  for (const line of lines) {
    const match = CHECKSUM_LINE.exec(line)
    if (!match) {
      if (/^[0-9a-fA-F]{64}$/.test(line)) continue
      return { ok: false, error: 'повреждённая строка файла сумм' }
    }
    const hash = (match[1] ?? '').toLowerCase()
    const name = (match[2] ?? '').trim()
    if (!name || name.startsWith('/') || name.startsWith('\\') || name.includes('/') || name.includes('\\') || name.split(/\s+/).length !== 1) {
      return { ok: false, error: 'файл сумм содержит путь или недопустимое имя' }
    }
    if (name === targetName) matches.push(hash)
  }
  if (matches.length === 0) return { ok: false, error: 'сумма для файла не найдена' }
  if (matches.length > 1) return { ok: false, error: 'несколько записей для одного файла' }
  return { ok: true, sha256: matches[0] as string }
}

function resolveChecksum(
  asset: RawAsset,
  name: string,
  releaseFiles: Map<string, string>,
): { ok: true; sha256: string; source: 'github-digest' | 'release-file' } | { ok: false; error: string } {
  const sources: { sha256: string; source: 'github-digest' | 'release-file' }[] = []
  if (asset.digest !== undefined && asset.digest !== null && asset.digest !== '') {
    if (typeof asset.digest !== 'string' || !/^sha256:[0-9a-fA-F]{64}$/.test(asset.digest)) {
      return { ok: false, error: 'некорректный digest' }
    }
    sources.push({ sha256: asset.digest.slice('sha256:'.length).toLowerCase(), source: 'github-digest' })
  }
  for (const [fileName, content] of releaseFiles) {
    if (fileName !== 'SHA256SUMS' && fileName !== `${name}.sha256`) continue
    const parsed = parseChecksumFile(content, fileName, name)
    if (!parsed.ok) return { ok: false, error: `${fileName}: ${parsed.error}` }
    sources.push({ sha256: parsed.sha256, source: 'release-file' })
  }
  if (sources.length === 0) return { ok: false, error: 'нет SHA-256' }
  const first = sources[0] as { sha256: string; source: 'github-digest' | 'release-file' }
  for (const candidate of sources.slice(1)) {
    if (candidate.sha256 !== first.sha256) return { ok: false, error: 'источники SHA-256 расходятся' }
  }
  return { ok: true, sha256: first.sha256, source: first.source }
}

export function validateReleaseNote(raw: RawRelease, repository: string): { note: ReleaseNote; parsed: ParsedVersion } | null {
  if (!raw || typeof raw !== 'object') return null
  if (raw.draft !== false || raw.prerelease !== false) return null
  const parsed = parseStableTag(raw.tag_name)
  if (!parsed) return null
  if (typeof raw.id !== 'number' || !Number.isSafeInteger(raw.id) || raw.id <= 0) return null
  if (typeof raw.published_at !== 'string') return null
  const published = new Date(raw.published_at)
  if (!raw.published_at || Number.isNaN(published.getTime())) return null
  if (validateReleaseHtmlUrl(raw.html_url, repository, raw.tag_name as string) !== null) return null
  const tag = raw.tag_name as string
  const title = typeof raw.name === 'string' && raw.name.trim() ? raw.name.trim().slice(0, 200) : tag
  const body = typeof raw.body === 'string' ? raw.body : ''
  return {
    parsed,
    note: {
      id: raw.id,
      tag,
      version: parsed.version,
      publishedAt: published.toISOString(),
      htmlUrl: raw.html_url as string,
      title,
      body,
    },
  }
}

function unavailable(reason: PackageUnavailableReason, detail?: string): PackageSlot {
  return detail ? { state: 'unavailable', reason, detail } : { state: 'unavailable', reason }
}

function processPackages(
  current: ReleaseNote | null,
  repository: string,
  assets: RawAsset[],
  releaseFiles: Map<string, string>,
  diagnostics: string[],
): Record<PackageKind, PackageSlot> {
  const result = {} as Record<PackageKind, PackageSlot>
  if (!current) {
    for (const kind of PACKAGE_KINDS) result[kind] = unavailable('missing')
    return result
  }
  const names = assets.map((a) => (typeof a?.name === 'string' ? a.name : ''))
  for (const kind of PACKAGE_KINDS) {
    const pattern = packageNamePattern(kind, current.version)
    const matchingAssets = assets.filter((a): a is RawAsset & { name: string } => typeof a?.name === 'string' && pattern.test(a.name))
    if (matchingAssets.length === 0) {
      const wrong = names.some((name) => wrongArchPattern(kind, current.version).test(name))
      result[kind] = wrong ? unavailable('wrong-arch') : unavailable('missing')
      if (wrong) diagnostics.push(`${kind}: найдена только сборка для другой архитектуры`)
      else diagnostics.push(`${kind}: пакет ${packageNamePattern(kind, current.version).source} не опубликован в выпуске ${current.version}`)
      continue
    }
    if (matchingAssets.length > 1) {
      result[kind] = unavailable('ambiguous')
      diagnostics.push(`${kind}: несколько подходящих файлов (${matchingAssets.map((a) => a.name).join(', ')})`)
      continue
    }
    const asset = matchingAssets[0] as RawAsset & { name: string }
    const name = asset.name
    const invalidReasons: string[] = []
    if (typeof asset.id !== 'number' || !Number.isSafeInteger(asset.id) || asset.id <= 0) invalidReasons.push('некорректный id')
    if (asset.state !== 'uploaded') invalidReasons.push('файл не завершён')
    if (typeof asset.size !== 'number' || !Number.isSafeInteger(asset.size) || asset.size <= 0) invalidReasons.push('некорректный размер')
    const urlError = validateAssetUrl(asset.browser_download_url, repository, current.tag, name)
    if (urlError) invalidReasons.push(urlError)
    const checksum = resolveChecksum(asset, name, releaseFiles)
    if (!checksum.ok) invalidReasons.push(checksum.error)
    if (invalidReasons.length > 0) {
      result[kind] = unavailable('unverified', invalidReasons.join('; '))
      diagnostics.push(`${kind} (${name}): ${invalidReasons.join('; ')}`)
      continue
    }
    const arch: 'x86_64' | 'amd64' = kind === 'deb' ? 'amd64' : 'x86_64'
    result[kind] = {
      state: 'ready',
      id: asset.id as number,
      name,
      arch,
      bytes: asset.size as number,
      url: asset.browser_download_url as string,
      sha256: (checksum as { ok: true; sha256: string }).sha256,
      checksumSource: (checksum as { ok: true; source: 'github-digest' | 'release-file' }).source,
    }
  }
  return result
}

export function createOfflineCatalog(repository: string, reason = 'Выдача приостановлена настройкой downloadsPaused'): Catalog {
  const packages = {} as Record<PackageKind, PackageSlot>
  for (const kind of PACKAGE_KINDS) packages[kind] = { state: 'unavailable', reason: 'paused' }
  return {
    schema: 1,
    origin: 'offline',
    repository,
    entries: [],
    currentId: null,
    packages,
    diagnostics: [reason],
    paused: true,
  }
}

export function normalizeCatalog(input: NormalizeInput): Catalog {
  const diagnostics: string[] = []
  if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(input.repository))
    throw new CatalogError('BAD_REPOSITORY', `Некорректное имя репозитория: ${JSON.stringify(input.repository)}`)
  if (!Array.isArray(input.releases)) throw new CatalogError('BAD_API_SHAPE', 'Ответ API releases не является массивом')

  const seenIds = new Set<number>()
  const valid: { note: ReleaseNote; parsed: ParsedVersion }[] = []
  for (const raw of input.releases) {
    if (!raw || typeof raw !== 'object') {
      diagnostics.push('Пропущена запись релиза неверной формы')
      continue
    }
    const rec = raw as RawRelease
    if (typeof rec.id === 'number') {
      if (seenIds.has(rec.id)) throw new CatalogError('DUPLICATE_RELEASE_ID', `Повторяющийся id релиза ${rec.id}`)
      seenIds.add(rec.id)
    }
    const checked = validateReleaseNote(rec, input.repository)
    if (!checked) {
      const tag = typeof rec.tag_name === 'string' ? rec.tag_name : 'без тега'
      diagnostics.push(`Релиз ${tag} не включён: черновик, предварительный выпуск или недопустимые метаданные`)
      continue
    }
    valid.push(checked)
  }

  valid.sort((a, b) => compareVersions(b.parsed, a.parsed))
  for (let i = 1; i < valid.length; i += 1) {
    const prev = valid[i - 1] as { note: ReleaseNote; parsed: ParsedVersion }
    const cur = valid[i] as { note: ReleaseNote; parsed: ParsedVersion }
    if (prev.parsed.version === cur.parsed.version) {
      throw new CatalogError(
        'VERSION_COLLISION',
        `Коллизия версии ${cur.parsed.version}: теги ${prev.note.tag} (id ${prev.note.id}) и ${cur.note.tag} (id ${cur.note.id})`,
      )
    }
  }

  let current: { note: ReleaseNote; parsed: ParsedVersion } | null = valid[0] ?? null
  if (input.pinnedVersion) {
    const found = valid.find((entry) => entry.parsed.version === input.pinnedVersion)
    if (!found) throw new CatalogError('PINNED_MISSING', `Закреплённая версия ${input.pinnedVersion} не найдена среди стабильных выпусков`)
    current = found
  }
  const entries = valid.map((entry) => entry.note)
  let assets: RawAsset[] = []
  let releaseFiles = new Map<string, string>()
  if (current) {
    const fromMap = input.assetsByRelease.get(current.note.id)
    if (!fromMap) throw new CatalogError('ASSETS_MISSING', `Для выбранного выпуска ${current.note.id} не получен список файлов`)
    assets = fromMap
    releaseFiles = input.checksumFiles?.get(current.note.id) ?? new Map()
  }
  const packages = processPackages(current?.note ?? null, input.repository, assets, releaseFiles, diagnostics)
  return {
    schema: 1,
    origin: input.origin,
    repository: input.repository,
    entries,
    currentId: current?.note.id ?? null,
    packages,
    diagnostics,
    paused: false,
  }
}

export function currentRelease(catalog: Catalog): ReleaseNote | null {
  if (catalog.currentId === null) return null
  return catalog.entries.find((entry) => entry.id === catalog.currentId) ?? null
}

export function closePackage(catalog: Catalog, kind: PackageKind, detail: string): Catalog {
  const nextPackages = { ...catalog.packages, [kind]: { state: 'unavailable', reason: 'unverified', detail } as PackageSlot }
  return {
    ...catalog,
    packages: nextPackages,
    diagnostics: [...catalog.diagnostics, `${kind}: ${detail}`],
  }
}

export function assertCatalogInvariants(catalog: Catalog): void {
  if (catalog.schema !== 1) throw new CatalogError('INVARIANT', 'schema != 1')
  const keys = Object.keys(catalog.packages).sort()
  if (keys.join(',') !== [...PACKAGE_KINDS].sort().join(',')) throw new CatalogError('INVARIANT', 'packages должен содержать ровно 4 ключа')
  if (catalog.origin === 'offline' && !catalog.paused) throw new CatalogError('INVARIANT', 'offline-каталог должен быть paused')
  const ids = new Set(catalog.entries.map((e) => e.id))
  if (ids.size !== catalog.entries.length) throw new CatalogError('INVARIANT', 'повторяющиеся id в entries')
  if (catalog.currentId === null) {
    for (const kind of PACKAGE_KINDS) {
      const slot = catalog.packages[kind]
      if (slot.state === 'ready') throw new CatalogError('INVARIANT', `ready-пакет ${kind} без текущего выпуска`)
    }
  } else {
    if (!ids.has(catalog.currentId)) throw new CatalogError('INVARIANT', 'currentId не найден в entries')
    const current = catalog.entries.find((e) => e.id === catalog.currentId) as ReleaseNote
    for (const kind of PACKAGE_KINDS) {
      const slot = catalog.packages[kind]
      if (slot.state === 'ready') {
        if (!slot.name.includes(current.version)) throw new CatalogError('INVARIANT', `${kind}: имя не содержит версию текущего выпуска`)
        if (!/^[0-9a-f]{64}$/.test(slot.sha256)) throw new CatalogError('INVARIANT', `${kind}: некорректная SHA-256`)
        if (!Number.isSafeInteger(slot.bytes) || slot.bytes <= 0) throw new CatalogError('INVARIANT', `${kind}: размер`)
        if (validateAssetUrl(slot.url, catalog.repository, current.tag, slot.name) !== null)
          throw new CatalogError('INVARIANT', `${kind}: URL не относится к текущему выпуску`)
      } else if ('url' in slot || 'sha256' in slot || 'bytes' in slot) {
        throw new CatalogError('INVARIANT', `${kind}: у недоступного пакета есть данные файла`)
      }
    }
  }
}
