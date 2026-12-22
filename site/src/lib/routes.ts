import { normalizeBase } from './config'

/** Join a site base and a relative route without duplicating the prefix. */
export function sitePath(base: string, relative: string): string {
  const normalizedBase = normalizeBase(base)
  const rel = relative.replace(/^\/+/, '')
  if (rel === '') return normalizedBase
  return `${normalizedBase}${rel}`
}

export function canonicalUrl(origin: string, base: string, relative = ''): string {
  return `${origin.replace(/\/$/, '')}${sitePath(base, relative)}`
}

export function versionSlug(version: string): string {
  return `v${version}`
}

export function versionPage(base: string, version: string): string {
  return sitePath(base, `changelog/${versionSlug(version)}/`)
}

export function changelogPage(base: string, page = 1): string {
  return page <= 1 ? sitePath(base, 'changelog/') : sitePath(base, `changelog/page/${page}/`)
}

export const GUIDE_PATHS = {
  home: '',
  overview: 'docs/',
  quickStart: 'docs/quick-start.html',
  requirements: 'docs/requirements.html',
  choose: 'docs/install/choose.html',
  arch: 'docs/install/arch.html',
  deb: 'docs/install/deb.html',
  rpm: 'docs/install/rpm.html',
  appimage: 'docs/install/appimage.html',
  android: 'docs/install/android.html',
  pair: 'docs/connect/pair.html',
  wifi: 'docs/connect/wifi.html',
  usbNetwork: 'docs/connect/usb-network.html',
  adb: 'docs/connect/adb.html',
  troubleshoot: 'docs/support/troubleshooting.html',
} as const

export function guideLink(base: string, key: keyof typeof GUIDE_PATHS): string {
  return sitePath(base, GUIDE_PATHS[key])
}
