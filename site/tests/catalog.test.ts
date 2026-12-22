import test from 'node:test'
import assert from 'node:assert/strict'
import {
  assertCatalogInvariants,
  createOfflineCatalog,
  normalizeCatalog,
  packageNamePattern,
  parseChecksumFile,
  parseStableTag,
  validateAssetUrl,
} from '../src/lib/catalog'
import { verifyCatalogDownloads, sha256Hex, fixturePayload } from '../src/lib/releases'
import { validateDistributionConfig } from '../src/lib/config'
import { CatalogError, type Catalog, type PackageSlot } from '../src/lib/types'
import { allAssets, assetFor, REPO, releaseFor, sha256 } from './helpers'

const payloadProvider = async (slot: Extract<PackageSlot, { state: 'ready' }>) =>
  Buffer.from(`synthetic ${slot.name}`)

test('F01: пустой массив, только черновики и предварительные версии дают 0 ссылок и 4 пояснения', () => {
  for (const releases of [
    [],
    [
      releaseFor('1.4.1', { id: 901, draft: true }),
      releaseFor('1.5.0-rc.1', { id: 902, prerelease: true, tag_name: 'v1.5.0-rc.1' }),
      releaseFor('nightly', { id: 903, tag_name: 'nightly' }),
    ],
  ]) {
    const catalog = normalizeCatalog({
      origin: 'fixture',
      repository: REPO,
      releases,
      assetsByRelease: new Map(),
    })
    assert.equal(catalog.entries.length, 0)
    assert.equal(catalog.currentId, null)
    for (const kind of ['arch', 'deb', 'rpm', 'appimage'] as const) {
      assert.equal(catalog.packages[kind].state, 'unavailable')
      assert.equal((catalog.packages[kind] as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'missing')
    }
    assertCatalogInvariants(catalog)
  }
})

test('F02: один релиз и четыре корректных файла дают четыре разные ссылки', async () => {
  const release = releaseFor('1.4.0')
  const assets = allAssets('1.4.0')
  const raw = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, assets]]),
  })
  const catalog = await verifyCatalogDownloads(raw, { provider: payloadProvider })
  const urls = new Set<string>()
  const sizes = new Set<number>()
  for (const kind of ['arch', 'deb', 'rpm', 'appimage'] as const) {
    const slot = catalog.packages[kind]
    assert.equal(slot.state, 'ready')
    if (slot.state !== 'ready') continue
    urls.add(slot.url)
    sizes.add(slot.bytes)
    assert.ok(slot.url.includes((release.tag_name as string) + '/' + slot.name))
    assert.equal(slot.sha256, sha256(Buffer.from(`synthetic ${slot.name}`)))
    assert.ok(slot.id > 0)
    assert.ok(slot.bytes > 0)
  }
  assert.equal(urls.size, 4)
  assert.equal(sizes.size, 4)
  assertCatalogInvariants(catalog)
})

test('F03: числовой порядок версий, предварительные версии исключены, дата сохраняется', () => {
  const releases = [
    releaseFor('1.9.9', { id: 11 }, REPO, '2026-12-01T00:00:00Z'),
    releaseFor('1.10.0', { id: 12 }, REPO, '2026-11-01T00:00:00Z'),
    releaseFor('2.0.0-rc.1', { id: 13, prerelease: true, tag_name: 'v2.0.0-rc.1' }),
    releaseFor('1.9.10', { id: 14 }, REPO, '2026-12-20T00:00:00Z'),
  ]
  const catalog = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases,
    assetsByRelease: new Map([[12, allAssets('1.10.0')]]),
  })
  assert.equal(catalog.entries[0]?.version, '1.10.0')
  assert.equal(catalog.entries[1]?.version, '1.9.10')
  assert.equal(catalog.entries[2]?.version, '1.9.9')
  assert.equal(catalog.entries.some((entry) => entry.version === '2.0.0-rc.1'), false)
  assert.equal(catalog.currentId, 12)
  assert.equal(catalog.entries.find((entry) => entry.id === 12)?.publishedAt, '2026-11-01T00:00:00.000Z')
  assert.equal(catalog.entries.find((entry) => entry.id === 14)?.publishedAt, '2026-12-20T00:00:00.000Z')
})

test('F04: контрольный пример §7.6 — две загрузки, разные причины недоступности, старый RPM не подставляется', async () => {
  const oldRelease = releaseFor('1.3.9', { id: 139 })
  const oldAssets = allAssets('1.3.9').map((a, i) => ({ ...a, id: 13900 + i }))
  const newRelease = releaseFor('1.4.0', { id: 140 })
  const arch = assetFor('1.4.0', 'arch', { id: 14001 })
  const deb = assetFor('1.4.0', 'deb', { id: 14002 })
  const appimage = assetFor('1.4.0', 'appimage', { id: 14004 })
  const rc = releaseFor('1.5.0-rc.1', { id: 150, prerelease: true })
  const raw = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [oldRelease, newRelease, rc],
    assetsByRelease: new Map([
      [139, oldAssets],
      [140, [arch, deb, appimage]],
    ]),
  })
  const catalog = await verifyCatalogDownloads(raw, {
    provider: async (slot) => {
      if (slot.name.includes('_amd64.deb')) return Buffer.from('испорченные байты')
      return Buffer.from(`synthetic ${slot.name}`)
    },
  })
  assert.equal(catalog.packages.arch.state, 'ready')
  assert.equal(catalog.packages.appimage.state, 'ready')
  assert.equal(catalog.packages.deb.state, 'unavailable')
  assert.equal((catalog.packages.deb as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'unverified')
  assert.equal(catalog.packages.rpm.state, 'unavailable')
  assert.equal((catalog.packages.rpm as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'missing')
  const readyUrls = Object.values(catalog.packages).filter((s) => s.state === 'ready').map((s) => (s as Extract<PackageSlot, { state: 'ready' }>).url)
  assert.equal(readyUrls.length, 2)
  assert.ok(readyUrls.every((url) => url.includes('/v1.4.0/')))
  assert.ok(catalog.diagnostics.some((line) => line.includes('rpm')) )
  assert.ok(catalog.diagnostics.some((line) => line.includes('deb')))
  assert.equal(catalog.entries.some((e) => e.version === '1.5.0-rc.1'), false)
})

test('F05: посторонние расширения, архивы, чужая архитектура и префикс не проходят как целевые файлы', () => {
  const release = releaseFor('1.4.0')
  const decoys = [
    'briskmic-1.4.0-1-x86_64.pkg.tar.zst.sha256',
    'briskmic-1.4.0-1.src.rpm',
    'briskmic-1.4.0.apk',
    'briskmic-1.4.0-linux-x86_64.tar.gz',
    'briskmic-1.4.0-x86_64.AppImage.zsync',
    'other-1.4.0-1-x86_64.pkg.tar.zst',
    'briskmic-debug-1.4.0-1-x86_64.pkg.tar.zst',
    'briskmic_1.4.0-1_arm64.deb',
    'briskmic-1.4.0-1.aarch64.rpm',
  ].map((name, index) => ({
    id: 700 + index,
    name,
    state: 'uploaded',
    size: 100,
    browser_download_url: `https://github.com/${REPO}/releases/download/v1.4.0/${name}`,
    digest: `sha256:${'a'.repeat(64)}`,
  }))
  const catalog = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, decoys]]),
  })
  for (const kind of ['arch', 'deb', 'rpm', 'appimage'] as const) {
    assert.equal(catalog.packages[kind].state, 'unavailable')
  }
  assert.equal((catalog.packages.deb as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'wrong-arch')
  assert.equal((catalog.packages.rpm as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'wrong-arch')
  assert.equal(packageNamePattern('deb', '1.4.0').test('briskmic-debug-1.4.0-1-x86_64.pkg.tar.zst'), false)
})

test('F06: две ревизии DEB — неоднозначность, один RPM остаётся доступным; первый элемент не выбирается', () => {
  const release = releaseFor('1.4.0')
  const deb1 = assetFor('1.4.0', 'deb', { id: 6101, name: 'briskmic_1.4.0-1_amd64.deb', browser_download_url: `https://github.com/${REPO}/releases/download/v1.4.0/briskmic_1.4.0-1_amd64.deb` })
  const deb2 = assetFor('1.4.0', 'deb', { id: 6102, name: 'briskmic_1.4.0-2_amd64.deb', browser_download_url: `https://github.com/${REPO}/releases/download/v1.4.0/briskmic_1.4.0-2_amd64.deb` })
  const rpm = assetFor('1.4.0', 'rpm', { id: 6103, name: 'briskmic-1.4.0-1.fc41.x86_64.rpm', browser_download_url: `https://github.com/${REPO}/releases/download/v1.4.0/briskmic-1.4.0-1.fc41.x86_64.rpm` })
  const catalog = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, [deb1, deb2, rpm]]]),
  })
  assert.equal(catalog.packages.deb.state, 'unavailable')
  assert.equal((catalog.packages.deb as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'ambiguous')
  assert.equal(catalog.packages.rpm.state, 'ready')
})

test('F07: сумма из SHA256SUMS, .sha256 и противоречия источников', async () => {
  const release = releaseFor('1.4.0')
  const name = 'briskmic_1.4.0-1_amd64.deb'
  const payload = Buffer.from('synthetic payload f07')
  const digest = sha256(payload)
  const base = assetFor('1.4.0', 'deb', {
    id: 7101,
    name,
    size: payload.byteLength,
    browser_download_url: `https://github.com/${REPO}/releases/download/v1.4.0/${name}`,
  })
  delete (base as { digest?: unknown }).digest
  const withSums = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, [base]]]),
    checksumFiles: new Map([[release.id as number, new Map([['SHA256SUMS', `${digest}  ${name}\n`]])]]),
  })
  assert.equal(withSums.packages.deb.state, 'ready')
  const verified = await verifyCatalogDownloads(withSums, { provider: async () => payload })
  assert.equal(verified.packages.deb.state, 'ready')
  assert.equal((verified.packages.deb as Extract<PackageSlot, { state: 'ready' }>).checksumSource, 'release-file')

  const withOwnFile = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, [base]]]),
    checksumFiles: new Map([[release.id as number, new Map([[`${name}.sha256`, `${digest}\n`]])]]),
  })
  assert.equal(withOwnFile.packages.deb.state, 'ready')

  const conflicting = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, [base]]]),
    checksumFiles: new Map([
      [
        release.id as number,
        new Map([['SHA256SUMS', `${digest}  ${name}\n${'b'.repeat(64)}  ${name}\n`]]),
      ],
    ]),
  })
  assert.equal(conflicting.packages.deb.state, 'unavailable')
  assert.equal((conflicting.packages.deb as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'unverified')

  const otherFile = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, [base]]]),
    checksumFiles: new Map([[release.id as number, new Map([['SHA256SUMS', `${'c'.repeat(64)}  other.deb\n`]])]]),
  })
  assert.equal(otherFile.packages.deb.state, 'unavailable')

  const mismatchSources = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [release],
    assetsByRelease: new Map([[release.id as number, [assetFor('1.4.0', 'deb', { id: 7102, name, digest: `sha256:${'d'.repeat(64)}` })]]]),
    checksumFiles: new Map([[release.id as number, new Map([['SHA256SUMS', `${digest}  ${name}\n`]])]]),
  })
  assert.equal(mismatchSources.packages.deb.state, 'unavailable')
  assert.equal((mismatchSources.packages.deb as Extract<PackageSlot, { state: 'unavailable' }>).reason, 'unverified')

  assert.equal(parseChecksumFile(`/абсолютный/путь  ${name}`, 'SHA256SUMS', name).ok, false)
  assert.equal(parseChecksumFile(`${digest}  /abs/${name}`, 'SHA256SUMS', name).ok, false)
  assert.equal(parseChecksumFile(`${digest}  other.deb`, `${name}.sha256`, name).ok, false)
})

test('F08: нулевой размер, незавершённый ресурс, чужой тег/домен/владелец и параметры URL закрывают файл', () => {
  const cases: Partial<{ id: number; size: number; state: string; url: string }>[] = [
    { id: 0 },
    { size: 0 },
    { size: -5 },
    { state: 'starter' },
    { url: `https://github.com/${REPO}/releases/download/v1.3.9/briskmic-1.4.0-1-x86_64.pkg.tar.zst` },
    { url: `https://github.com/evil/repo/releases/download/v1.4.0/briskmic-1.4.0-1-x86_64.pkg.tar.zst` },
    { url: `https://github.com.evil.test/${REPO}/releases/download/v1.4.0/briskmic-1.4.0-1-x86_64.pkg.tar.zst` },
    { url: `https://user:pass@github.com/${REPO}/releases/download/v1.4.0/briskmic-1.4.0-1-x86_64.pkg.zst` },
    { url: `http://github.com/${REPO}/releases/download/v1.4.0/briskmic-1.4.0-1-x86_64.pkg.tar.zst` },
    { url: `https://github.com/${REPO}/releases/download/v1.4.0/briskmic-1.4.0-1-x86_64.pkg.tar.zst?token=1` },
    { url: `https://github.com/${REPO}/releases/download/v1.4.0/briskmic-1.4.0-1-x86_64%2f.pkg.tar.zst` },
  ]
  const release = releaseFor('1.4.0')
  for (const c of cases) {
    const name = 'briskmic-1.4.0-1-x86_64.pkg.tar.zst'
    const asset = assetFor('1.4.0', 'arch', {
      id: c.id ?? 8001,
      size: c.size ?? 100,
      state: c.state ?? 'uploaded',
      browser_download_url: c.url ?? `https://github.com/${REPO}/releases/download/v1.4.0/${name}`,
    })
    const catalog = normalizeCatalog({
      origin: 'fixture',
      repository: REPO,
      releases: [release],
      assetsByRelease: new Map([[release.id as number, [asset]]]),
    })
    assert.equal(catalog.packages.arch.state, 'unavailable', JSON.stringify(c))
  }
  assert.equal(validateAssetUrl(`https://github.com/${REPO}/releases/download/v1.4.0/briskmic-1.4.0-1-x86_64.pkg.tar.zst`, REPO, 'v1.4.0', 'briskmic-1.4.0-1-x86_64.pkg.tar.zst'), null)
})

test('F10: коллизия v1.2.3 и 1.2.3 с разными id блокирует нормализацию', () => {
  assert.throws(
    () =>
      normalizeCatalog({
        origin: 'fixture',
        repository: REPO,
        releases: [
          releaseFor('1.2.3', { id: 1, tag_name: 'v1.2.3', html_url: `https://github.com/${REPO}/releases/tag/v1.2.3` }),
          releaseFor('1.2.3', { id: 2, tag_name: '1.2.3', html_url: `https://github.com/${REPO}/releases/tag/1.2.3` }),
        ],
        assetsByRelease: new Map(),
      }),
    (error: unknown) => error instanceof CatalogError && error.code === 'VERSION_COLLISION',
  )
})

test('F15: явная приостановка создаёт offline-каталог без ссылок', () => {
  const catalog = createOfflineCatalog('')
  assert.equal(catalog.origin, 'offline')
  assert.equal(catalog.paused, true)
  assert.equal(catalog.currentId, null)
  assert.equal(catalog.entries.length, 0)
  for (const kind of ['arch', 'deb', 'rpm', 'appimage'] as const) {
    assert.deepEqual(catalog.packages[kind], { state: 'unavailable', reason: 'paused' })
  }
  assertCatalogInvariants(catalog)
})

test('F16: конфигурация Android отклоняет debug/unsigned и требует подтверждение', () => {
  const base = {
    schema: 1,
    repository: '',
    downloadsPaused: false,
    pinnedVersion: null,
    android: {
      status: 'unavailable',
      minAndroid: '10',
      abi: 'arm64-v8a',
      url: null,
      source: null,
      verified: false,
    },
  }
  assert.equal(validateDistributionConfig(base).android.status, 'unavailable')
  assert.throws(() =>
    validateDistributionConfig({
      ...base,
      android: { ...base.android, status: 'available', url: 'https://example.org/app.apk', source: 'example', verified: false },
    }),
  )
  assert.throws(() =>
    validateDistributionConfig({
      ...base,
      android: { ...base.android, status: 'available', url: 'https://example.org/app-debug.apk', source: 'example', verified: true },
    }),
  )
  const ok = validateDistributionConfig({
    ...base,
    android: { ...base.android, status: 'available', url: 'https://example.org/briskmic-1.4.0.apk', source: 'https://example.org/releases', verified: true },
  })
  assert.equal(ok.android.status, 'available')
})

test('parseStableTag и проверка даты: нестабильные теги отклоняются', () => {
  assert.deepEqual(parseStableTag('v1.4.0'), { version: '1.4.0', major: 1, minor: 4, patch: 0 })
  assert.deepEqual(parseStableTag('01.4.0'), null)
  assert.deepEqual(parseStableTag('v1.4.0-beta'), null)
  assert.deepEqual(parseStableTag('nightly'), null)
  const invalidDate = normalizeCatalog({
    origin: 'fixture',
    repository: REPO,
    releases: [releaseFor('1.4.0', { published_at: 'not-a-date' })],
    assetsByRelease: new Map(),
  })
  assert.equal(invalidDate.entries.length, 0)
  assert.equal(sha256Hex('abc'), 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad')
  assert.equal(fixturePayload('x', 10).byteLength, 10)
})
