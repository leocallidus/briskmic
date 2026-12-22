import test from 'node:test'
import assert from 'node:assert/strict'
import {
  escapeHtml,
  extractPreviewItems,
  markdownToPlainText,
  parseBlocks,
  parseInline,
  renderMarkdownToHtml,
  renderNote,
  sanitizeHref,
} from '../src/lib/markdown'
import { normalizeBase, validateDistributionConfig, validateOrigin } from '../src/lib/config'
import { paginateReleases } from '../src/lib/changelog'
import { canonicalUrl, versionPage } from '../src/lib/routes'
import type { ReleaseNote } from '../src/lib/types'

test('F11: Markdown — абзацы, списки, таблицы, код и выделение', () => {
  const md = [
    'Первый абзац с **жирным**, *курсивом* и `кодом`.',
    '',
    '## Раздел',
    '',
    '- пункт один',
    '- пункт два',
    '',
    '| Формат | Архитектура |',
    '| --- | --- |',
    '| `.deb` | `amd64` |',
    '',
    '```bash',
    'echo "<b>код</b>"',
    '```',
  ].join('\n')
  const html = renderMarkdownToHtml(md)
  assert.match(html, /<p>Первый абзац с <strong>жирным<\/strong>, <em>курсивом<\/em> и <code>кодом<\/code>\.<\/p>/)
  assert.match(html, /<h2>Раздел<\/h2>/)
  assert.match(html, /<ul><li>пункт один<\/li><li>пункт два<\/li><\/ul>/)
  assert.match(html, /<div class="table-wrap"><table>/)
  assert.match(html, /<th scope="col">Формат<\/th>/)
  assert.match(html, /<pre><code class="language-bash">echo &quot;&lt;b&gt;код&lt;\/b&gt;&quot;<\/code><\/pre>/)
})

test('F11: сырой HTML экранируется, опасные ссылки не становятся ссылками', () => {
  const md = [
    '<script>alert(1)</script>',
    '',
    '<img src="https://tracker.example/pixel.png" onerror="alert(1)">',
    '',
    '[ссылка](javascript:alert(1))',
    '[data](data:text/html;base64,PHNjcmlwdD4=)',
    '[file](file:///etc/passwd)',
    '[протокол-относительная](//evil.example/x)',
    '[картинка](https://tracker.example/p.gif)',
    '[безопасная](https://example.org/docs)',
    '',
    '![alt-текст](https://tracker.example/pixel.png)',
  ].join('\n')
  const html = renderMarkdownToHtml(md, { relativeBase: '/briskmic/' })
  assert.equal(/<script/i.test(html), false)
  assert.equal(/<img/i.test(html), false)
  assert.equal(html.includes('javascript:'), false)
  assert.equal(html.includes('data:text/html'), false)
  assert.equal(html.includes('file:///'), false)
  assert.equal(html.includes('//evil.example'), false)
  assert.match(html, /<a href="https:\/\/tracker\.example\/p\.gif" rel="noopener noreferrer nofollow">картинка<\/a>/)
  assert.equal(html.includes('alt-текст'), true)
  assert.match(html, /<a href="https:\/\/example\.org\/docs" rel="noopener noreferrer nofollow">безопасная<\/a>/)
  assert.equal(html.includes('&lt;script&gt;alert(1)&lt;/script&gt;'), true)
  assert.equal(/<[^>]+\sonerror=/i.test(html), false)
})

test('F11: относительные ссылки разрешены только с известной базой и внутри неё', () => {
  const md = '[глава](install/arch.html) [вне](/other/page.html) [якорь](#checksum)'
  const withBase = renderMarkdownToHtml(md, { relativeBase: '/briskmic/' })
  assert.match(withBase, /<a href="\/briskmic\/install\/arch\.html"/)
  assert.equal(withBase.includes('/other/page.html'), false)
  assert.match(withBase, /<a href="\/briskmic\/#checksum"/)
  const withoutBase = renderMarkdownToHtml(md)
  assert.equal(/<a /.test(withoutBase), false)
  assert.equal(sanitizeHref('/relative', {}).ok, false)
  assert.equal(sanitizeHref('https://example.org/x', {}).ok, true)
  assert.equal(sanitizeHref('http://example.org/x', {}).ok, false)
  assert.equal(sanitizeHref('mailto:user@example.org', {}).ok, true)
  assert.equal(sanitizeHref('https://user:pass@example.org/x', {}).ok, false)
})

test('F11: превью ставит предупреждения перед обновлением вперёд, не обрывает фразу и пустое описание обрабатывается', () => {
  const md = [
    'Коротко о выпуске.',
    '',
    '## Добавлено',
    '- Новая возможность.',
    '',
    '## Перед обновлением',
    '- Закройте приложение и не выключайте компьютер во время установки.',
    '',
    '## Исправлено',
    '- Исправлена ошибка.',
  ].join('\n')
  const rendered = renderNote(md)
  assert.equal(rendered.hasBody, true)
  assert.equal(rendered.previewItems.length, 3)
  assert.equal(rendered.previewItems[0]?.prioritized, true)
  assert.match(rendered.previewItems[0]?.text ?? '', /Закройте приложение и не выключайте компьютер во время установки\.$/)
  const empty = renderNote('   \n')
  assert.equal(empty.hasBody, false)
  assert.equal(empty.previewItems.length, 0)
  assert.equal(markdownToPlainText('**Жирный** и `код`'), 'Жирный и код')
  assert.equal(parseInline('`x`')[0]?.type, 'code')
  assert.ok(parseBlocks('## Заголовок')[0]?.type === 'heading')
  assert.equal(extractPreviewItems(parseBlocks('Абзац без списка.')).length, 1)
  assert.equal(escapeHtml('<x a="1">'), '&lt;x a=&quot;1&quot;&gt;')
})

test('Конфигурация: нормализация базы, проверка origin и distribution', () => {
  assert.equal(normalizeBase('/briskmic'), '/briskmic/')
  assert.equal(normalizeBase(''), '/')
  assert.equal(normalizeBase('/'), '/')
  assert.throws(() => normalizeBase('//evil/'))
  assert.throws(() => normalizeBase('/a/../b/'))
  assert.throws(() => normalizeBase('/a?x=1'))
  assert.equal(validateOrigin('https://example.github.io'), 'https://example.github.io')
  assert.throws(() => validateOrigin('http://example.github.io'))
  assert.equal(validateOrigin('http://127.0.0.1:4173', { allowLocalHttp: true }), 'http://127.0.0.1:4173')
  assert.throws(() => validateOrigin('https://user:pass@example.github.io'))
  assert.throws(() => validateOrigin('https://example.github.io/path'))
  const raw = {
    schema: 1,
    repository: 'owner/repo',
    downloadsPaused: false,
    pinnedVersion: '1.4.0',
    android: { status: 'unavailable', minAndroid: '10', abi: 'arm64-v8a', url: null, source: null, verified: false },
  }
  assert.equal(validateDistributionConfig(raw).pinnedVersion, '1.4.0')
  assert.throws(() => validateDistributionConfig({ ...raw, repository: 'bad repo' }))
  assert.throws(() => validateDistributionConfig({ ...raw, downloadsPaused: 'yes' }))
})

test('Пагинация журнала по 20 записей и маршруты версий', () => {
  const entries: ReleaseNote[] = Array.from({ length: 45 }, (_v, i) => ({
    id: i + 1,
    tag: `v1.0.${44 - i}`,
    version: `1.0.${44 - i}`,
    publishedAt: '2026-01-01T00:00:00Z',
    htmlUrl: `https://github.com/owner/repo/releases/tag/v1.0.${44 - i}`,
    title: '',
    body: '',
  }))
  const p1 = paginateReleases(entries, 1)
  assert.equal(p1.items.length, 20)
  assert.equal(p1.totalPages, 3)
  assert.equal(p1.items[0]?.id, 1)
  const p3 = paginateReleases(entries, 3)
  assert.equal(p3.items.length, 5)
  assert.equal(p3.items[0]?.id, 41)
  assert.throws(() => paginateReleases(entries, 4))
  assert.throws(() => paginateReleases(entries, 0))
  assert.equal(paginateReleases([], 1).totalPages, 1)
  assert.equal(canonicalUrl('https://example.github.io', '/briskmic/', 'docs/'), 'https://example.github.io/briskmic/docs/')
  assert.equal(versionPage('/briskmic/', '1.4.0'), '/briskmic/changelog/v1.4.0/')
  assert.equal(versionPage('/', '1.4.0'), '/changelog/v1.4.0/')
})
