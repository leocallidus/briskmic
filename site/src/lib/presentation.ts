import { GUIDE_PATHS } from './routes'
import type { PackageKind, PackageSlot } from './types'

export type PackageDefinition = {
  kind: PackageKind
  anchor: PackageKind
  title: string
  formatLabel: string
  archLabel: string
  actionLabel: string
  guideLabel: string
  guidePath: string
  logos: { src: string; alt: string; className?: string }[]
  note?: string
}

export const PACKAGE_DEFINITIONS: readonly PackageDefinition[] = [
  {
    kind: 'arch',
    anchor: 'arch',
    title: 'Arch Linux',
    formatLabel: '.pkg.tar.zst',
    archLabel: 'x86_64',
    actionLabel: 'Скачать .pkg.tar.zst',
    guideLabel: 'Как установить .pkg.tar.zst',
    guidePath: GUIDE_PATHS.arch,
    logos: [{ src: 'logos/arch.svg', alt: '', className: 'logo-arch' }],
  },
  {
    kind: 'deb',
    anchor: 'deb',
    title: 'Debian / Ubuntu',
    formatLabel: '.deb',
    archLabel: 'amd64 (x86-64)',
    actionLabel: 'Скачать .deb',
    guideLabel: 'Как установить .deb',
    guidePath: GUIDE_PATHS.deb,
    logos: [
      { src: 'logos/debian.svg', alt: '', className: 'logo-debian' },
      { src: 'logos/ubuntu.svg', alt: '', className: 'logo-ubuntu' },
    ],
  },
  {
    kind: 'rpm',
    anchor: 'rpm',
    title: 'Fedora',
    formatLabel: '.rpm',
    archLabel: 'x86_64',
    actionLabel: 'Скачать .rpm',
    guideLabel: 'Как установить .rpm',
    guidePath: GUIDE_PATHS.rpm,
    logos: [{ src: 'logos/fedora.png', alt: '', className: 'logo-fedora' }],
  },
  {
    kind: 'appimage',
    anchor: 'appimage',
    title: 'AppImage',
    formatLabel: '.AppImage',
    archLabel: 'x86_64',
    actionLabel: 'Скачать .AppImage',
    guideLabel: 'Как запустить .AppImage',
    guidePath: GUIDE_PATHS.appimage,
    logos: [{ src: 'logos/appimage.svg', alt: '', className: 'logo-appimage' }],
    note: 'Переносимый формат запуска, не отдельный дистрибутив.',
  },
]

export function packageDefinition(kind: PackageKind): PackageDefinition {
  const found = PACKAGE_DEFINITIONS.find((item) => item.kind === kind)
  if (!found) throw new Error(`Неизвестный формат пакета: ${kind}`)
  return found
}

export function formatBytesMiB(bytes: number): string {
  const value = bytes / 1_048_576
  return `${new Intl.NumberFormat('ru-RU', { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(value)} МиБ`
}

export function formatBytesExact(bytes: number): string {
  return `${new Intl.NumberFormat('ru-RU').format(bytes)} ${pluralBytes(bytes)}`
}

function pluralBytes(n: number): string {
  const mod10 = n % 10
  const mod100 = n % 100
  if (mod10 === 1 && mod100 !== 11) return 'байт'
  if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return 'байта'
  return 'байт'
}

export function formatDateRu(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return new Intl.DateTimeFormat('ru-RU', {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  })
    .format(date)
    .replace(' г.', '')
}

export function formatDateTimeAttr(iso: string): string {
  const date = new Date(iso)
  return Number.isNaN(date.getTime()) ? iso : date.toISOString()
}

export function unavailableTitle(kind: PackageKind, slot: Extract<PackageSlot, { state: 'unavailable' }>, hasRelease: boolean): string {
  const def = packageDefinition(kind)
  if (slot.reason === 'paused') return 'Загрузки приостановлены'
  if (!hasRelease) return 'Публичных выпусков пока нет'
  switch (slot.reason) {
    case 'missing':
      return `Для этой версии пакет ${def.formatLabel} не опубликован`
    case 'wrong-arch':
      return 'Сборка для x86-64 отсутствует'
    case 'ambiguous':
      return `Пакет ${def.formatLabel} этой версии пока не выбран`
    case 'unverified':
      return 'Загрузка временно недоступна. Проверяем файл'
  }
}

export function unavailableDetail(slot: Extract<PackageSlot, { state: 'unavailable' }>, hasRelease: boolean): string {
  if (slot.reason === 'paused') return 'Выдача файлов приостановлена. Инструкции и руководство остаются доступны.'
  if (!hasRelease) return 'После публикации первого стабильного выпуска здесь появится файл с проверенной суммой.'
  switch (slot.reason) {
    case 'missing':
      return 'Остальные форматы текущего выпуска можно скачать отдельно. Не используйте файл от другой версии.'
    case 'wrong-arch':
      return 'Опубликованный файл предназначен для другой архитектуры. Откройте требования и проверьте свою систему.'
    case 'ambiguous':
      return 'В выпуске несколько подходящих файлов. Опубликуйте один однозначный пакет или уточните выбор.'
    case 'unverified':
      return 'Файл не будет предложен до подтверждения размера и SHA-256. Можно открыть руководство и проверить свою систему.'
  }
}
