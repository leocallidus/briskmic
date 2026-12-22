import { createHash } from 'node:crypto'
import type { RawAsset, RawRelease } from '../src/lib/catalog'

export const REPO = 'example/briskmic-fixture'
export const TAG = 'v1.4.0'

export function sha256(data: Buffer | string): string {
  return createHash('sha256').update(data).digest('hex')
}

export function assetFor(
  version: string,
  kind: 'arch' | 'deb' | 'rpm' | 'appimage',
  overrides: Partial<RawAsset> = {},
  repo = REPO,
  tag?: string,
): RawAsset {
  const names: Record<string, string> = {
    arch: `briskmic-${version}-1-x86_64.pkg.tar.zst`,
    deb: `briskmic_${version}-1_amd64.deb`,
    rpm: `briskmic-${version}-1.x86_64.rpm`,
    appimage: `briskmic-${version}-x86_64.AppImage`,
  }
  const name = names[kind] as string
  const payload = Buffer.from(`synthetic ${name}`)
  const t = tag ?? `v${version}`
  const idBase: Record<string, number> = { arch: 1, deb: 2, rpm: 3, appimage: 4 }
  const base: RawAsset = {
    id: 1000 + idBase[kind]!,
    name,
    state: 'uploaded',
    size: payload.byteLength,
    browser_download_url: `https://github.com/${repo}/releases/download/${t}/${name}`,
    digest: `sha256:${sha256(payload)}`,
  }
  return { ...base, ...overrides }
}

export function releaseFor(
  version: string,
  overrides: Partial<RawRelease> = {},
  repo = REPO,
  date = '2026-12-18T10:00:00Z',
): RawRelease {
  const tag = `v${version}`
  return {
    id: 1000 + Math.round(Number(version.split('.').join('')) % 100000),
    tag_name: tag,
    name: `briskmic ${version}`,
    draft: false,
    prerelease: false,
    published_at: date,
    html_url: `https://github.com/${repo}/releases/tag/${tag}`,
    body: `Изменения версии ${version}.`,
    assets: [],
    ...overrides,
  }
}

export function allAssets(version: string, repo = REPO, tag?: string): RawAsset[] {
  return (['arch', 'deb', 'rpm', 'appimage'] as const).map((kind, index) =>
    assetFor(version, kind, { id: 5000 + index }, repo, tag),
  )
}
