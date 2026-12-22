import type { ReleaseNote } from './types'

export const CHANGELOG_PAGE_SIZE = 20

export type PaginatedReleases = {
  items: ReleaseNote[]
  page: number
  totalPages: number
  totalItems: number
}

export function paginateReleases(
  entries: readonly ReleaseNote[],
  page: number,
  pageSize = CHANGELOG_PAGE_SIZE,
): PaginatedReleases {
  if (!Number.isInteger(pageSize) || pageSize <= 0) throw new RangeError('pageSize должен быть положительным целым')
  if (!Number.isInteger(page) || page < 1) throw new RangeError('Номер страницы должен быть положительным целым')
  const totalItems = entries.length
  const totalPages = Math.max(1, Math.ceil(totalItems / pageSize))
  if (page > totalPages) throw new RangeError(`Страница ${page} вне диапазона 1..${totalPages}`)
  const start = (page - 1) * pageSize
  return {
    items: entries.slice(start, start + pageSize),
    page,
    totalPages,
    totalItems,
  }
}
