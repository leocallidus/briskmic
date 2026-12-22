export type PackageKind = 'arch' | 'deb' | 'rpm' | 'appimage'

export type PackageUnavailableReason =
  | 'missing'
  | 'wrong-arch'
  | 'ambiguous'
  | 'unverified'
  | 'paused'

export type PackageSlot =
  | { state: 'unavailable'; reason: PackageUnavailableReason; detail?: string }
  | {
      state: 'ready'
      id: number
      name: string
      arch: 'x86_64' | 'amd64'
      bytes: number
      url: string
      sha256: string
      checksumSource: 'github-digest' | 'release-file'
    }

export type ReleaseNote = {
  id: number
  tag: string
  version: string
  publishedAt: string
  htmlUrl: string
  title: string
  body: string
}

export type CatalogOrigin = 'github' | 'fixture' | 'offline'

export type Catalog = {
  schema: 1
  origin: CatalogOrigin
  repository: string
  entries: ReleaseNote[]
  currentId: number | null
  packages: Record<PackageKind, PackageSlot>
  /** Non-fatal normalization notes for build logs; never included in public HTML. */
  diagnostics: string[]
  paused: boolean
}

export type AndroidClientConfig = {
  status: 'unavailable' | 'available'
  minAndroid: string
  abi: string
  url: string | null
  source: string | null
  verified: boolean
}

export type DistributionConfig = {
  schema: 1
  repository: string
  downloadsPaused: boolean
  pinnedVersion: string | null
  android: AndroidClientConfig
  notes?: string
}

export type CompatibilityCheck = {
  system: string
  status: string
  detail: string
}

export type CompatibilityConfig = {
  guideEdition: string
  guideDate: string
  verifiedAppVersion: string
  targetSystems: string[]
  checks: CompatibilityCheck[]
}

export class CatalogError extends Error {
  readonly code: string
  constructor(code: string, message: string) {
    super(message)
    this.name = 'CatalogError'
    this.code = code
  }
}

export function isPackageKind(value: string): value is PackageKind {
  return value === 'arch' || value === 'deb' || value === 'rpm' || value === 'appimage'
}
