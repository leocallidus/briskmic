import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type {
  AndroidClientConfig,
  CompatibilityConfig,
  DistributionConfig,
} from './types'

export function normalizeBase(input: string): string {
  let value = input.trim()
  if (value === '' || value === '/') return '/'
  if (!value.startsWith('/')) value = '/' + value
  if (!value.endsWith('/')) value += '/'
  if (value.includes('//')) throw new Error(`Недопустимый SITE_BASE: двойной слеш в ${JSON.stringify(input)}`)
  if (value.includes('?') || value.includes('#') || value.includes('\\'))
    throw new Error(`Недопустимый SITE_BASE: параметры, якорь или обратный слеш в ${JSON.stringify(input)}`)
  if (!/^\/[A-Za-z0-9._~\-/]*\/$/.test(value))
    throw new Error(`Недопустимый SITE_BASE: разрешены только безопасные сегменты пути (${JSON.stringify(input)})`)
  const segments = value.split('/').filter(Boolean)
  for (const segment of segments) {
    if (segment === '.' || segment === '..')
      throw new Error(`Недопустимый SITE_BASE: сегмент ${segment} запрещён`)
  }
  return value
}

export function validateOrigin(raw: string, options: { allowLocalHttp?: boolean } = {}): string {
  let url: URL
  try {
    url = new URL(raw)
  } catch {
    throw new Error(`Недопустимый SITE_ORIGIN: ${JSON.stringify(raw)}`)
  }
  if (url.username || url.password) throw new Error('SITE_ORIGIN не должен содержать логин или пароль')
  if (url.pathname !== '/' || url.search || url.hash)
    throw new Error('SITE_ORIGIN должен содержать только схему, хост и необязательный порт')
  const localHosts = new Set(['127.0.0.1', 'localhost', '[::1]'])
  const isLocal = localHosts.has(url.hostname)
  if (url.protocol === 'http:') {
    if (!(options.allowLocalHttp && isLocal))
      throw new Error('Для публикации требуется HTTPS (HTTP допустим только для локального просмотра)')
  } else if (url.protocol !== 'https:') {
    throw new Error('SITE_ORIGIN должен использовать HTTPS')
  }
  if (!url.hostname) throw new Error('SITE_ORIGIN без хоста')
  const port = url.port ? `:${url.port}` : ''
  return `${url.protocol}//${url.hostname}${port}`
}

export function joinUrl(origin: string, base: string, path = ''): string {
  const cleanOrigin = origin.replace(/\/$/, '')
  const cleanBase = normalizeBase(base)
  const cleanPath = path.replace(/^\/+/, '')
  return `${cleanOrigin}${cleanBase}${cleanPath}`
}

export function readJson<T>(root: string, relativePath: string): T {
  const full = resolve(root, relativePath)
  let parsed: unknown
  try {
    parsed = JSON.parse(readFileSync(full, 'utf8'))
  } catch (error) {
    throw new Error(`Не удалось прочитать JSON ${relativePath}: ${(error as Error).message}`)
  }
  return parsed as T
}

export function validateDistributionConfig(raw: unknown): DistributionConfig {
  if (!raw || typeof raw !== 'object') throw new Error('distribution.json: ожидается объект')
  const value = raw as Record<string, unknown>
  if (value.schema !== 1) throw new Error('distribution.json: поддерживается только schema = 1')
  const repository = typeof value.repository === 'string' ? value.repository.trim() : ''
  if (repository && !/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repository))
    throw new Error('distribution.json: repository должен быть OWNER/REPO')
  if (typeof value.downloadsPaused !== 'boolean')
    throw new Error('distribution.json: downloadsPaused должен быть boolean')
  const pinned = value.pinnedVersion
  if (pinned !== null && (typeof pinned !== 'string' || !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(pinned)))
    throw new Error('distribution.json: pinnedVersion должен быть null или MAJOR.MINOR.PATCH')
  const androidRaw = value.android
  if (!androidRaw || typeof androidRaw !== 'object') throw new Error('distribution.json: нет android')
  const a = androidRaw as Record<string, unknown>
  if (a.status !== 'unavailable' && a.status !== 'available')
    throw new Error('distribution.json: android.status')
  if (typeof a.minAndroid !== 'string' || typeof a.abi !== 'string')
    throw new Error('distribution.json: android.minAndroid и android.abi обязательны')
  if (typeof a.verified !== 'boolean') throw new Error('distribution.json: android.verified')
  let url: string | null = null
  if (a.url !== null && a.url !== undefined) {
    if (typeof a.url !== 'string') throw new Error('distribution.json: android.url')
    let parsed: URL
    try {
      parsed = new URL(a.url)
    } catch {
      throw new Error('distribution.json: android.url не является URL')
    }
    if (parsed.protocol !== 'https:') throw new Error('distribution.json: android.url должен быть HTTPS')
    url = parsed.toString()
  }
  const source = typeof a.source === 'string' && a.source.trim() ? a.source.trim() : null
  if (a.status === 'available') {
    if (!a.verified || !url || !source)
      throw new Error('distribution.json: доступный Android-клиент требует verified=true, source и HTTPS url')
    if (/(unsigned|debug|test)/i.test(url) || /(unsigned|debug|test)/i.test(source))
      throw new Error('distribution.json: отладочные и неподписанные сборки запрещены')
  } else {
    url = null
  }
  return {
    schema: 1,
    repository,
    downloadsPaused: value.downloadsPaused,
    pinnedVersion: (pinned as string | null) ?? null,
    android: {
      status: a.status,
      minAndroid: a.minAndroid,
      abi: a.abi,
      url,
      source,
      verified: a.verified,
    },
    ...(typeof value.notes === 'string' ? { notes: value.notes } : {}),
  }
}

export function validateCompatibilityConfig(raw: unknown): CompatibilityConfig {
  if (!raw || typeof raw !== 'object') throw new Error('compatibility.json: ожидается объект')
  const v = raw as Record<string, unknown>
  if (typeof v.guideEdition !== 'string' || !/^\d+\.\d+$/.test(v.guideEdition))
    throw new Error('compatibility.json: guideEdition')
  if (typeof v.guideDate !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(v.guideDate))
    throw new Error('compatibility.json: guideDate')
  if (typeof v.verifiedAppVersion !== 'string' || !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(v.verifiedAppVersion))
    throw new Error('compatibility.json: verifiedAppVersion')
  if (!Array.isArray(v.targetSystems) || !v.targetSystems.every((s) => typeof s === 'string'))
    throw new Error('compatibility.json: targetSystems')
  if (!Array.isArray(v.checks)) throw new Error('compatibility.json: checks')
  const checks = v.checks.map((item, i) => {
    if (!item || typeof item !== 'object') throw new Error(`compatibility.json: checks[${i}]`)
    const c = item as Record<string, unknown>
    if (typeof c.system !== 'string' || typeof c.status !== 'string' || typeof c.detail !== 'string')
      throw new Error(`compatibility.json: checks[${i}] поля`)
    return { system: c.system, status: c.status, detail: c.detail }
  })
  return {
    guideEdition: v.guideEdition,
    guideDate: v.guideDate,
    verifiedAppVersion: v.verifiedAppVersion,
    targetSystems: v.targetSystems as string[],
    checks,
  }
}

export const PACKAGE_KINDS = ['arch', 'deb', 'rpm', 'appimage'] as const
