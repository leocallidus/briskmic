import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import {
  CatalogError,
  type Catalog,
  type PackageKind,
  type PackageSlot,
} from './types'
import {
  assertCatalogInvariants,
  closePackage,
  compareVersions,
  normalizeCatalog,
  PACKAGE_KINDS,
  parseStableTag,
  validateAssetUrl,
  validateReleaseNote,
  type RawAsset,
  type RawRelease,
} from './catalog'

export type GhResult = { status: number; stdout: string; stderr: string }
export type GhRunner = (args: string[]) => GhResult
export type FetchLike = typeof fetch
export type SleepFn = (ms: number) => Promise<void>

export type ReleaseFetchDeps = {
  runGh?: GhRunner
  fetchImpl?: FetchLike
  sleep?: SleepFn
  retryDelaysMs?: number[]
  requestTimeoutMs?: number
}

const defaultSleep: SleepFn = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

export function runGhCli(args: string[]): GhResult {
  const result = spawnSync('gh', args, {
    encoding: 'utf8',
    shell: false,
    timeout: 120_000,
    env: { ...process.env, GH_PAGER: 'cat', GH_PROMPT_DISABLED: '1' },
  })
  return {
    status: result.status ?? (result.error ? 1 : 0),
    stdout: result.stdout ?? '',
    stderr: (result.stderr ?? '') + (result.error ? `\n${result.error.message}` : ''),
  }
}

function isTransientGhFailure(result: GhResult): boolean {
  const text = `${result.stderr}\n${result.stdout}`
  if (/\b(HTTP )?(429|500|502|503|504)\b/i.test(text)) return true
  if (/timeout|timed out|время ожидания|connection reset|ECONNRESET|ETIMEDOUT|EAI_AGAIN|temporarily unavailable/i.test(text)) return true
  if (/secondary rate limit|rate limit exceeded|abuse detection/i.test(text)) return true
  if (/HTTP 403/i.test(text) && /rate limit/i.test(text)) return true
  return false
}

export async function ghPaginated<T = unknown>(
  path: string,
  deps: ReleaseFetchDeps = {},
): Promise<T[]> {
  const runner = deps.runGh ?? runGhCli
  const sleep = deps.sleep ?? defaultSleep
  const retryDelays = deps.retryDelaysMs ?? [400, 1200, 3000]
  const attempts = retryDelays.length + 1
  let lastError = ''
  for (let attempt = 0; attempt < attempts; attempt += 1) {
    const result = runner(['api', '--method', 'GET', '--paginate', '--slurp', path])
    if (result.status === 0) {
      let parsed: unknown
      try {
        parsed = JSON.parse(result.stdout)
      } catch {
        throw new CatalogError('API_BAD_JSON', `gh api вернул повреждённый JSON для ${path}`)
      }
      if (!Array.isArray(parsed)) throw new CatalogError('BAD_API_SHAPE', `Ожидался массив страниц для ${path}`)
      const flat: T[] = []
      for (const page of parsed) {
        if (!Array.isArray(page)) throw new CatalogError('BAD_API_SHAPE', `Страница ответа не массив для ${path}`)
        for (const item of page) flat.push(item as T)
      }
      return flat
    }
    lastError = result.stderr.trim() || `код ${result.status}`
    const text = `${result.stderr}\n${result.stdout}`
    if (isTransientGhFailure(result)) {
      if (attempt < attempts - 1) {
        await sleep(retryDelays[attempt] ?? 1000)
        continue
      }
      throw new CatalogError('API_TRANSIENT', `GitHub API временно недоступен (${lastError})`)
    }
    if (/HTTP 404|Not Found/i.test(text)) throw new CatalogError('REPOSITORY_NOT_FOUND', `Репозиторий или ресурс не найден: ${lastError}`)
    if (/HTTP 401|HTTP 403|authentication|authorization|forbidden/i.test(text))
      throw new CatalogError('API_AUTH', `GitHub API отклонил доступ: ${lastError}`)
    throw new CatalogError('API_ERROR', `Ошибка GitHub API: ${lastError}`)
  }
  throw new CatalogError('API_TRANSIENT', `GitHub API временно недоступен (${lastError})`)
}

function isAllowedRedirectHost(hostname: string): boolean {
  const host = hostname.toLowerCase()
  return host === 'github.com' || host === 'githubusercontent.com' || host.endsWith('.githubusercontent.com')
}

function isTransientHttpStatus(status: number): boolean {
  return status === 408 || status === 425 || status === 429 || status >= 500
}

async function fetchWithTimeout(fetchImpl: FetchLike, url: string, timeoutMs: number): Promise<Response> {
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), timeoutMs)
  try {
    return await fetchImpl(url, {
      method: 'GET',
      redirect: 'manual',
      signal: controller.signal,
      headers: { 'User-Agent': 'briskmic-site-build' },
    })
  } finally {
    clearTimeout(timer)
  }
}

type DownloadOutcome =
  | { ok: true; bytes: number; sha256: string }
  | { ok: false; kind: 'not-found' | 'rejected'; status?: number; detail: string }

async function downloadAndHash(
  url: string,
  expectedBytes: number,
  deps: ReleaseFetchDeps,
): Promise<DownloadOutcome> {
  const fetchImpl = deps.fetchImpl ?? fetch
  const sleep = deps.sleep ?? defaultSleep
  const timeoutMs = deps.requestTimeoutMs ?? 30_000
  const retryDelays = deps.retryDelaysMs ?? [400, 1200, 3000]
  let currentUrl = url
  for (let redirects = 0; redirects <= 5; redirects += 1) {
    let response: Response
    let attempt = 0
    for (;;) {
      try {
        response = await fetchWithTimeout(fetchImpl, currentUrl, timeoutMs)
      } catch (error) {
        if (attempt < retryDelays.length) {
          await sleep(retryDelays[attempt] ?? 1000)
          attempt += 1
          continue
        }
        throw new CatalogError('ASSET_FETCH_FAILED', `Не удалось скачать файл для проверки: ${(error as Error).message}`)
      }
      if (isTransientHttpStatus(response.status) && attempt < retryDelays.length) {
        await response.body?.cancel().catch(() => undefined)
        await sleep(retryDelays[attempt] ?? 1000)
        attempt += 1
        continue
      }
      break
    }
    if (isTransientHttpStatus(response.status)) {
      await response.body?.cancel().catch(() => undefined)
      throw new CatalogError('ASSET_FETCH_FAILED', `GitHub вернул HTTP ${response.status} при проверке файла`)
    }
    if (response.status >= 300 && response.status < 400) {
      await response.body?.cancel().catch(() => undefined)
      const location = response.headers.get('location')
      if (!location) return { ok: false, kind: 'rejected', status: response.status, detail: 'перенаправление без Location' }
      let next: URL
      try {
        next = new URL(location, currentUrl)
      } catch {
        return { ok: false, kind: 'rejected', detail: 'некорректное перенаправление' }
      }
      if (next.protocol !== 'https:' || !isAllowedRedirectHost(next.hostname))
        return { ok: false, kind: 'rejected', detail: 'перенаправление на недоверенный хост' }
      currentUrl = next.toString()
      continue
    }
    if (response.status === 404 || response.status === 410) {
      await response.body?.cancel().catch(() => undefined)
      return { ok: false, kind: 'not-found', status: response.status, detail: `HTTP ${response.status}` }
    }
    if (!response.ok) {
      await response.body?.cancel().catch(() => undefined)
      return { ok: false, kind: 'rejected', status: response.status, detail: `HTTP ${response.status}` }
    }
    const contentLength = response.headers.get('content-length')
    if (contentLength && Number(contentLength) > expectedBytes) {
      await response.body?.cancel().catch(() => undefined)
      return { ok: false, kind: 'rejected', detail: 'размер больше ожидаемого' }
    }
    if (!response.body) return { ok: false, kind: 'rejected', detail: 'пустой ответ' }
    const reader = response.body.getReader()
    const hash = createHash('sha256')
    let total = 0
    try {
      for (;;) {
        const { done, value } = await reader.read()
        if (done) break
        if (!value) continue
        total += value.byteLength
        if (total > expectedBytes) {
          await reader.cancel().catch(() => undefined)
          return { ok: false, kind: 'rejected', detail: 'получено больше байтов, чем заявлено' }
        }
        hash.update(value)
      }
    } catch (error) {
      throw new CatalogError('ASSET_FETCH_FAILED', `Обрыв при чтении файла: ${(error as Error).message}`)
    }
    return { ok: true, bytes: total, sha256: hash.digest('hex') }
  }
  return { ok: false, kind: 'rejected', detail: 'превышено число перенаправлений' }
}

async function fetchTextLimited(url: string, deps: ReleaseFetchDeps, maxBytes = 65_536): Promise<string | null> {
  const fetchImpl = deps.fetchImpl ?? fetch
  const sleep = deps.sleep ?? defaultSleep
  const timeoutMs = deps.requestTimeoutMs ?? 30_000
  const retryDelays = deps.retryDelaysMs ?? [400, 1200, 3000]
  let currentUrl = url
  for (let redirects = 0; redirects <= 5; redirects += 1) {
    let response: Response
    for (let attempt = 0; ; attempt += 1) {
      try {
        response = await fetchWithTimeout(fetchImpl, currentUrl, timeoutMs)
      } catch (error) {
        if (attempt < retryDelays.length) {
          await sleep(retryDelays[attempt] ?? 1000)
          continue
        }
        throw new CatalogError('CHECKSUM_FETCH_FAILED', `Не удалось получить файл сумм: ${(error as Error).message}`)
      }
      if (isTransientHttpStatus(response.status) && attempt < retryDelays.length) {
        await response.body?.cancel().catch(() => undefined)
        await sleep(retryDelays[attempt] ?? 1000)
        continue
      }
      break
    }
    if (isTransientHttpStatus(response.status))
      throw new CatalogError('CHECKSUM_FETCH_FAILED', `GitHub вернул HTTP ${response.status} для файла сумм`)
    if (response.status >= 300 && response.status < 400) {
      await response.body?.cancel().catch(() => undefined)
      const location = response.headers.get('location')
      if (!location) return null
      let next: URL
      try {
        next = new URL(location, currentUrl)
      } catch {
        return null
      }
      if (next.protocol !== 'https:' || !isAllowedRedirectHost(next.hostname)) return null
      currentUrl = next.toString()
      continue
    }
    if (!response.ok) {
      await response.body?.cancel().catch(() => undefined)
      return null
    }
    const reader = response.body?.getReader()
    if (!reader) return ''
    const chunks: Uint8Array[] = []
    let total = 0
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      if (!value) continue
      total += value.byteLength
      if (total > maxBytes) {
        await reader.cancel().catch(() => undefined)
        return null
      }
      chunks.push(value)
    }
    return new TextDecoder().decode(Buffer.concat(chunks.map((c) => Buffer.from(c))))
  }
  return null
}

export type GithubCatalogOptions = ReleaseFetchDeps & {
  repository: string
  pinnedVersion?: string | null
}

export async function loadGithubCatalog(options: GithubCatalogOptions): Promise<Catalog> {
  const { repository, pinnedVersion } = options
  const releases = await ghPaginated<RawRelease>(`repos/${repository}/releases?per_page=100`, options)
  type Candidate = { id: number; tag: string; version: string }
  const candidates: Candidate[] = []
  const seen = new Set<number>()
  for (const raw of releases) {
    if (!raw || typeof raw !== 'object') continue
    if (typeof raw.id === 'number') {
      if (seen.has(raw.id)) throw new CatalogError('DUPLICATE_RELEASE_ID', `Повторяющийся id релиза ${raw.id}`)
      seen.add(raw.id)
    }
    const checked = validateReleaseNote(raw, repository)
    if (!checked) continue
    candidates.push({ id: checked.note.id, tag: checked.note.tag, version: checked.parsed.version })
  }
  if (pinnedVersion) {
    const pinned = candidates.find((c) => c.version === pinnedVersion)
    if (!pinned) throw new CatalogError('PINNED_MISSING', `Закреплённая версия ${pinnedVersion} не найдена среди стабильных выпусков`)
  }
  candidates.sort((a, b) => compareVersions(parseStableTag(b.tag) as NonNullable<ReturnType<typeof parseStableTag>>, parseStableTag(a.tag) as NonNullable<ReturnType<typeof parseStableTag>>))
  const selected = pinnedVersion ? candidates.find((c) => c.version === pinnedVersion) : candidates[0]
  const assetsByRelease = new Map<number, RawAsset[]>()
  const checksumFiles = new Map<number, Map<string, string>>()
  if (selected) {
    const assets = await ghPaginated<RawAsset>(`repos/${repository}/releases/${selected.id}/assets?per_page=100`, options)
    assetsByRelease.set(selected.id, assets)
    const files = new Map<string, string>()
    for (const asset of assets) {
      if (!asset || typeof asset !== 'object') continue
      if (typeof asset.name !== 'string') continue
      if (asset.name !== 'SHA256SUMS' && !asset.name.endsWith('.sha256')) continue
      if (asset.state !== 'uploaded') continue
      if (validateAssetUrl(asset.browser_download_url, repository, selected.tag, asset.name) !== null) continue
      if (typeof asset.size === 'number' && (asset.size <= 0 || asset.size > 65_536)) continue
      const text = await fetchTextLimited(asset.browser_download_url as string, options)
      if (text !== null) files.set(asset.name, text)
    }
    if (files.size > 0) checksumFiles.set(selected.id, files)
  }
  return normalizeCatalog({
    origin: 'github',
    repository,
    releases,
    assetsByRelease,
    checksumFiles,
    pinnedVersion: pinnedVersion ?? null,
  })
}

export type PayloadProvider = (slot: Extract<PackageSlot, { state: 'ready' }>, kind: PackageKind) => Promise<Buffer | null>

export async function verifyCatalogDownloads(
  catalog: Catalog,
  options: {
    provider: PayloadProvider
    label?: string
  },
): Promise<Catalog> {
  let next = catalog
  for (const kind of PACKAGE_KINDS) {
    const slot = next.packages[kind]
    if (slot.state !== 'ready') continue
    const payload = await options.provider(slot, kind)
    if (!payload) {
      next = closePackage(next, kind, `файл ${slot.name} не найден при проверке целостности`)
      continue
    }
    const hash = createHash('sha256').update(payload).digest('hex')
    if (payload.byteLength !== slot.bytes || hash !== slot.sha256) {
      next = await closePackage(next, kind, `целостность ${slot.name} не подтверждена (размер или SHA-256 не совпали)`)
      continue
    }
  }
  assertCatalogInvariants(next)
  return next
}

export async function verifyGithubDownloads(catalog: Catalog, deps: ReleaseFetchDeps = {}): Promise<Catalog> {
  let next = catalog
  for (const kind of PACKAGE_KINDS) {
    const slot = next.packages[kind]
    if (slot.state !== 'ready') continue
    const urlError = validateAssetUrl(slot.url, catalog.repository, catalog.entries.find((e) => e.id === catalog.currentId)?.tag ?? '', slot.name)
    if (urlError) {
      next = closePackage(next, kind, `URL не прошёл проверку: ${urlError}`)
      continue
    }
    const outcome = await downloadAndHash(slot.url, slot.bytes, deps)
    if (!outcome.ok) {
      if (outcome.kind === 'not-found') {
        next = closePackage(next, kind, `файл ${slot.name} недоступен у источника (${outcome.detail})`)
      } else {
        next = closePackage(next, kind, `загрузка ${slot.name} не прошла проверку целостности (${outcome.detail})`)
      }
      continue
    }
    if (outcome.bytes !== slot.bytes || outcome.sha256 !== slot.sha256) {
      next = closePackage(next, kind, `целостность ${slot.name} не подтверждена: фактические байты или SHA-256 не совпали`)
    }
  }
  assertCatalogInvariants(next)
  return next
}

export function sha256Hex(data: Buffer | string): string {
  return createHash('sha256').update(data).digest('hex')
}

/** Deterministic synthetic payload for a fixture asset (clearly not a real package). */
export function fixturePayload(seed: string, size: number): Buffer {
  const pattern = Buffer.from(`BRISKMIC-FIXTURE-NOT-FOR-DEPLOY:${seed}:`, 'utf8')
  const out = Buffer.alloc(size)
  let offset = 0
  let block = 0
  while (offset < size) {
    const piece = Buffer.concat([pattern, Buffer.from(String(block), 'ascii'), Buffer.from('\n', 'ascii')])
    const copy = Math.min(piece.length, size - offset)
    piece.copy(out, offset, 0, copy)
    offset += copy
    block += 1
  }
  return out
}
