import { mkdirSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { createHash } from 'node:crypto'
import { fixturePayload } from '../src/lib/releases'

const root = resolve(import.meta.dirname, '..')
const fixturesDir = resolve(root, 'tests/fixtures')
const assetsDir = resolve(fixturesDir, 'assets')
mkdirSync(assetsDir, { recursive: true })

const repo = 'example/briskmic-fixture'

const versions: Record<string, { id: number; tag: string; date: string; sizes: Record<string, number>; body: string }> = {
  '1.4.0': {
    id: 1400,
    tag: 'v1.4.0',
    date: '2026-12-18T10:00:00Z',
    sizes: { arch: 2_516_582, deb: 3_145_728, rpm: 2_935_012, appimage: 2_202_009 },
    body: `Версия 1.4.0 упрощает выбор файла для вашей системы и добавляет отдельную инструкцию для AppImage.

## Перед обновлением
- Закройте briskmic на компьютере и телефоне перед заменой пакета.
- Скачайте файл того же формата, что и установленный: Arch, Debian/Ubuntu или Fedora.

## Добавлено
- Отдельная глава для AppImage: запуск без системной установки и замена файла при обновлении.
- В журнале выпусков у каждой версии есть постоянная страница и дата публикации.

## Исправлено
- В списке загрузок размер файла показывается в МиБ по фактическим байтам.

## Известные ограничения
- Публичная сборка для Android пока недоступна; для передачи звука нужны оба приложения.
- Два направления одновременно в этой версии не поддерживаются.`,
  },
  '1.3.9': {
    id: 1390,
    tag: 'v1.3.9',
    date: '2026-11-02T09:30:00Z',
    sizes: { arch: 2_505_120, deb: 3_131_392, rpm: 2_921_344, appimage: 2_190_000 },
    body: `Версия 1.3.9 исправляет отображение длинных имён файлов и описание установки.

## Добавлено
- Подсказка по выбору архитектуры \`x86_64\` и \`amd64\`.

## Исправлено
- Кнопка копирования SHA-256 больше не теряет фокус.

| Формат | Архитектура |
| --- | --- |
| \`.deb\` | \`amd64\` |
| \`.rpm\` | \`x86_64\` |`,
  },
}

const kindNames: Record<string, (v: string) => string> = {
  arch: (v) => `briskmic-${v}-1-x86_64.pkg.tar.zst`,
  deb: (v) => `briskmic_${v}-1_amd64.deb`,
  rpm: (v) => `briskmic-${v}-1.x86_64.rpm`,
  appimage: (v) => `briskmic-${v}-x86_64.AppImage`,
}

const releases: unknown[] = []
for (const [version, info] of Object.entries(versions)) {
  releases.push({
    id: info.id,
    tag_name: info.tag,
    name: `briskmic ${version}`,
    draft: false,
    prerelease: false,
    published_at: info.date,
    html_url: `https://github.com/${repo}/releases/tag/${info.tag}`,
    body: info.body,
    assets: [],
  })
  const assets = Object.entries(info.sizes).map(([kind, size], index) => {
    const name = kindNames[kind]!(version)
    const digest = createHash('sha256').update(fixturePayload(name, size)).digest('hex')
    return {
      id: info.id * 10 + index + 1,
      name,
      label: '',
      state: 'uploaded',
      size,
      content_type: 'application/octet-stream',
      browser_download_url: `https://github.com/${repo}/releases/download/${info.tag}/${name}`,
      digest: `sha256:${digest}`,
    }
  })
  writeFileSync(resolve(assetsDir, `${info.id}.json`), JSON.stringify(assets, null, 2) + '\n')
}

releases.push({
  id: 1500,
  tag_name: 'v1.5.0-rc.1',
  name: 'briskmic 1.5.0-rc.1',
  draft: false,
  prerelease: true,
  published_at: '2026-12-20T12:00:00Z',
  html_url: `https://github.com/${repo}/releases/tag/v1.5.0-rc.1`,
  body: 'Предварительный выпуск не должен попадать в архив.',
  assets: [],
})
releases.push({
  id: 1410,
  tag_name: 'v1.4.1',
  name: 'briskmic 1.4.1 (черновик)',
  draft: true,
  prerelease: false,
  published_at: '2026-12-21T12:00:00Z',
  html_url: `https://github.com/${repo}/releases/tag/v1.4.1`,
  body: 'Черновик не должен публиковаться.',
  assets: [],
})
releases.push({
  id: 1501,
  tag_name: 'nightly',
  name: 'nightly',
  draft: false,
  prerelease: false,
  published_at: '2026-12-21T13:00:00Z',
  html_url: `https://github.com/${repo}/releases/tag/nightly`,
  body: 'Служебный тег не должен считаться стабильной версией.',
  assets: [],
})
writeFileSync(resolve(fixturesDir, 'releases.json'), JSON.stringify(releases, null, 2) + '\n')
console.log('Синтетические фикстуры записаны в', fixturesDir)
