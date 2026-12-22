import test from 'node:test'
import assert from 'node:assert/strict'
import {
  ghPaginated,
  loadGithubCatalog,
  verifyGithubDownloads,
  type GhResult,
  type GhRunner,
} from '../src/lib/releases'
import { CatalogError, type PackageSlot } from '../src/lib/types'
import { allAssets, assetFor, REPO, releaseFor, sha256 } from './helpers'

function okJson(value: unknown): GhResult {
  return { status: 0, stdout: JSON.stringify(value), stderr: '' }
}

test('F09: пагинация gh api --slurp собирает все страницы релизов и файлов', async () => {
  const calls: string[][] = []
  const runner: GhRunner = (args) => {
    calls.push(args)
    const path = args[args.length - 1] ?? ''
    if (path.includes('/assets')) {
      return okJson([
        [{ id: 1, name: 'a' }],
        [{ id: 2, name: 'b' }],
      ])
    }
    return okJson([[{ id: 1 }], [{ id: 2 }], [{ id: 3 }]])
  }
  const releases = await ghPaginated<{ id: number }>(`repos/${REPO}/releases?per_page=100`, { runGh: runner, sleep: async () => {} })
  assert.deepEqual(releases.map((r) => r.id), [1, 2, 3])
  const assets = await ghPaginated<{ id: number }>(`repos/${REPO}/releases/1/assets?per_page=100`, { runGh: runner, sleep: async () => {} })
  assert.deepEqual(assets.map((a) => a.id), [1, 2])
  assert.ok(calls.every((args) => args.includes('--paginate') && args.includes('--slurp')))
})

test('F09: loadGithubCatalog получает выбранный релиз и нужный файл с последней страницы', async () => {
  const oldRelease = releaseFor('1.3.9', { id: 139 })
  const release = releaseFor('1.4.0', { id: 140 })
  const assets = allAssets('1.4.0')
  const runner: GhRunner = (args) => {
    const path = args[args.length - 1] ?? ''
    if (path.includes('/releases/140/assets')) {
      return okJson([assets.slice(0, 2), assets.slice(2)])
    }
    if (path.includes('/releases?')) {
      return okJson([[oldRelease], [release]])
    }
    throw new Error(`unexpected gh call ${path}`)
  }
  const catalog = await loadGithubCatalog({ repository: REPO, runGh: runner, sleep: async () => {} })
  assert.equal(catalog.currentId, 140)
  assert.equal(catalog.entries.length, 2)
  for (const kind of ['arch', 'deb', 'rpm', 'appimage'] as const) {
    assert.equal(catalog.packages[kind].state, 'ready')
  }
  const asset = catalog.packages.arch
  assert.equal(asset.state, 'ready')
})

test('F07/F09: loadGithubCatalog скачивает SHA256SUMS без авторизации, если digest отсутствует', async () => {
  const release = releaseFor('1.4.0', { id: 141 })
  const asset = assetFor('1.4.0', 'deb', { id: 9001, digest: undefined })
  delete (asset as { digest?: unknown }).digest
  const name = asset.name as string
  const payload = Buffer.from(`synthetic ${name}`)
  const sumName = 'SHA256SUMS'
  const sumUrl = `https://github.com/${REPO}/releases/download/v1.4.0/${sumName}`
  const sumsAsset = {
    id: 9002,
    name: sumName,
    state: 'uploaded',
    size: 100,
    browser_download_url: sumUrl,
  }
  let fetchCalls = 0
  const fetchImpl = (async (input: RequestInfo | URL) => {
    fetchCalls += 1
    const url = String(input)
    if (url === sumUrl) return new Response(`${sha256(payload)}  ${name}\n`, { status: 200, headers: { 'content-type': 'text/plain' } })
    throw new Error(`unexpected fetch ${url}`)
  }) as unknown as typeof fetch
  const runner: GhRunner = (args) => {
    const path = args[args.length - 1] ?? ''
    if (path.includes('/assets')) return okJson([[sumsAsset, asset]])
    if (path.includes('/releases?')) return okJson([[release]])
    throw new Error('bad path')
  }
  const catalog = await loadGithubCatalog({ repository: REPO, runGh: runner, fetchImpl, sleep: async () => {} })
  assert.equal(fetchCalls, 1)
  assert.equal(catalog.packages.deb.state, 'ready')
  assert.equal((catalog.packages.deb as Extract<PackageSlot, { state: 'ready' }>).checksumSource, 'release-file')
})

test('F12: временные сбои gh повторяются ограниченно, постоянные и ошибки JSON различаются', async () => {
  let calls = 0
  const flaky: GhRunner = () => {
    calls += 1
    if (calls < 3) return { status: 1, stdout: '', stderr: 'gh: HTTP 503 Service Unavailable' }
    return okJson([[{ id: 1 }]])
  }
  const result = await ghPaginated<{ id: number }>('repos/a/b/releases', { runGh: flaky, sleep: async () => {}, retryDelaysMs: [0, 0] })
  assert.equal(calls, 3)
  assert.equal(result[0]?.id, 1)

  let attempts = 0
  const limited: GhRunner = () => {
    attempts += 1
    return { status: 1, stdout: '', stderr: 'gh: HTTP 429 Too Many Requests' }
  }
  await assert.rejects(
    () => ghPaginated('repos/a/b/releases', { runGh: limited, sleep: async () => {}, retryDelaysMs: [0, 0] }),
    (error: unknown) => error instanceof CatalogError && error.code === 'API_TRANSIENT',
  )
  assert.equal(attempts, 3)

  let authCalls = 0
  const unauthorized: GhRunner = () => {
    authCalls += 1
    return { status: 1, stdout: '', stderr: 'gh: HTTP 403 Forbidden' }
  }
  await assert.rejects(
    () => ghPaginated('repos/a/b/releases', { runGh: unauthorized, sleep: async () => {}, retryDelaysMs: [0, 0] }),
    (error: unknown) => error instanceof CatalogError && error.code === 'API_AUTH',
  )
  assert.equal(authCalls, 1)

  await assert.rejects(
    () => ghPaginated('repos/a/b/releases', { runGh: () => ({ status: 0, stdout: '{bad json', stderr: '' }), sleep: async () => {} }),
    (error: unknown) => error instanceof CatalogError && error.code === 'API_BAD_JSON',
  )
  await assert.rejects(
    () => ghPaginated('repos/a/b/releases', { runGh: () => ({ status: 1, stdout: '', stderr: 'gh: Not Found (HTTP 404)' }), sleep: async () => {} }),
    (error: unknown) => error instanceof CatalogError && error.code === 'REPOSITORY_NOT_FOUND',
  )
})

test('F12/F04: проверка байтов — 404 закрывает файл, сетевой сбой останавливает сборку, несовпадение закрывает формат', async () => {
  const release = releaseFor('1.4.0', { id: 200 })
  const arch = assetFor('1.4.0', 'arch', { id: 201 })
  const deb = assetFor('1.4.0', 'deb', { id: 202 })
  const runner: GhRunner = (args) => {
    const path = args[args.length - 1] ?? ''
    if (path.includes('/assets')) return okJson([[arch, deb]])
    return okJson([[release]])
  }
  const catalog = await loadGithubCatalog({ repository: REPO, runGh: runner, sleep: async () => {} })
  const archPayload = Buffer.from(`synthetic ${arch.name as string}`)
  const debUrl = deb.browser_download_url as string
  let fails = 0
  const fetchImpl = (async (input: RequestInfo | URL) => {
    const url = String(input)
    if (url === arch.browser_download_url) return new Response(archPayload, { status: 200 })
    if (url === debUrl) {
      fails += 1
      if (fails === 1) return new Response('Service Unavailable', { status: 503 })
      return new Response(Buffer.from('wrong bytes'), { status: 200 })
    }
    throw new Error(`unexpected ${url}`)
  }) as unknown as typeof fetch
  const verified = await verifyGithubDownloads(catalog, { fetchImpl, sleep: async () => {}, retryDelaysMs: [0] })
  assert.equal(verified.packages.arch.state, 'ready')
  assert.equal(verified.packages.deb.state, 'unavailable')
  assert.equal((verified.packages.deb as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'unverified')

  const fetch404 = (async (input: RequestInfo | URL) => {
    const url = String(input)
    if (url === arch.browser_download_url) return new Response(archPayload, { status: 200 })
    return new Response('gone', { status: 404 })
  }) as unknown as typeof fetch
  const verified404 = await verifyGithubDownloads(catalog, { fetchImpl: fetch404, sleep: async () => {}, retryDelaysMs: [0] })
  assert.equal(verified404.packages.deb.state, 'unavailable')

  const fetchBroken = (async (input: RequestInfo | URL) => {
    const url = String(input)
    if (url === arch.browser_download_url) throw new Error('network down')
    return new Response(archPayload, { status: 200 })
  }) as unknown as typeof fetch
  await assert.rejects(
    () => verifyGithubDownloads(catalog, { fetchImpl: fetchBroken, sleep: async () => {}, retryDelaysMs: [0], requestTimeoutMs: 1000 }),
    (error: unknown) => error instanceof CatalogError && error.code === 'ASSET_FETCH_FAILED',
  )

  const redirectBad = (async (input: RequestInfo | URL) => {
    const url = String(input)
    if (url === arch.browser_download_url) {
      return new Response(null, { status: 302, headers: { location: 'https://evil.example/file' } })
    }
    return new Response(archPayload, { status: 200 })
  }) as unknown as typeof fetch
  const verifiedRedirect = await verifyGithubDownloads(catalog, { fetchImpl: redirectBad, sleep: async () => {}, retryDelaysMs: [0] })
  assert.equal(verifiedRedirect.packages.arch.state, 'unavailable')
})

test('F13: обновление заметок без смены тега и удаление записи отражаются в нормализации', async () => {
  const release = releaseFor('1.4.0', { id: 300, body: 'Старое описание.' })
  const runner: GhRunner = (args) => {
    const path = args[args.length - 1] ?? ''
    if (path.includes('/assets')) return okJson([allAssets('1.4.0')])
    return okJson([[release]])
  }
  const first = await loadGithubCatalog({ repository: REPO, runGh: runner, sleep: async () => {} })
  assert.equal(first.entries[0]?.body, 'Старое описание.')
  const releaseUpdated = { ...release, body: 'Новое описание без смены тега.' }
  const runner2: GhRunner = (args) => {
    const path = args[args.length - 1] ?? ''
    if (path.includes('/assets')) return okJson([allAssets('1.4.0')])
    return okJson([[releaseUpdated]])
  }
  const second = await loadGithubCatalog({ repository: REPO, runGh: runner2, sleep: async () => {} })
  assert.equal(second.entries[0]?.body, 'Новое описание без смены тега.')
  const removed = await loadGithubCatalog({ repository: REPO, runGh: () => okJson([[]]), sleep: async () => {} })
  assert.equal(removed.entries.length, 0)
  assert.equal(removed.currentId, null)
})
