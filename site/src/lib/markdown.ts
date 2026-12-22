import { normalizeBase } from './config'

export type InlineNode =
  | { type: 'text'; value: string }
  | { type: 'code'; value: string }
  | { type: 'strong'; children: InlineNode[] }
  | { type: 'em'; children: InlineNode[] }
  | { type: 'link'; href: string; external: boolean; children: InlineNode[] }

export type ListBlock = { type: 'list'; ordered: boolean; items: InlineNode[][] }

export type BlockNode =
  | { type: 'heading'; level: 2 | 3 | 4; children: InlineNode[] }
  | { type: 'paragraph'; children: InlineNode[] }
  | ListBlock
  | { type: 'code'; lang: string; value: string }
  | { type: 'table'; header: InlineNode[][]; rows: InlineNode[][][] }
  | { type: 'blockquote'; blocks: BlockNode[] }
  | { type: 'hr' }

export type MarkdownOptions = {
  /** Known site base, e.g. "/briskmic/". Relative links are rejected without it. */
  relativeBase?: string
}

export function escapeHtml(value: string): string {
  return value
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

function isAllowedScheme(scheme: string): boolean {
  return scheme === 'https' || scheme === 'mailto'
}

type HrefResult = { ok: true; href: string; external: boolean } | { ok: false }

export function sanitizeHref(raw: string, options: MarkdownOptions = {}): HrefResult {
  const value = raw.trim()
  if (!value || value.length > 2000 || /[\u0000-\u001f\u007f\s]/.test(value)) return { ok: false }
  if (value.startsWith('//') || value.includes('\\')) return { ok: false }
  const schemeMatch = /^([A-Za-z][A-Za-z0-9+.-]*):/.exec(value)
  if (schemeMatch) {
    const scheme = (schemeMatch[1] ?? '').toLowerCase()
    if (!isAllowedScheme(scheme)) return { ok: false }
    try {
      if (scheme === 'mailto') {
        const decoded = value.slice('mailto:'.length)
        if (!decoded || decoded.startsWith('//')) return { ok: false }
        return { ok: true, href: value, external: true }
      }
      const url = new URL(value)
      if (url.protocol !== 'https:' || !url.hostname || url.username || url.password) return { ok: false }
      return { ok: true, href: url.toString(), external: true }
    } catch {
      return { ok: false }
    }
  }
  if (!options.relativeBase) return { ok: false }
  let base: string
  try {
    base = normalizeBase(options.relativeBase)
  } catch {
    return { ok: false }
  }
  try {
    const url = new URL(value, `https://site.invalid${base}`)
    if (url.origin !== 'https://site.invalid') return { ok: false }
    if (!url.pathname.startsWith(base)) return { ok: false }
    return { ok: true, href: `${url.pathname}${url.search}${url.hash}`, external: false }
  } catch {
    return { ok: false }
  }
}

function findClosing(text: string, marker: string, from: number): number {
  return text.indexOf(marker, from)
}

export function parseInline(raw: string, options: MarkdownOptions = {}): InlineNode[] {
  const nodes: InlineNode[] = []
  let text = ''
  const pushText = (): void => {
    if (text) {
      nodes.push({ type: 'text', value: text })
      text = ''
    }
  }
  let i = 0
  while (i < raw.length) {
    const ch = raw[i] ?? ''
    if (ch === '`') {
      const end = findClosing(raw, '`', i + 1)
      if (end > i + 1) {
        pushText()
        nodes.push({ type: 'code', value: raw.slice(i + 1, end).trim() })
        i = end + 1
        continue
      }
    }
    if (ch === '!' && raw[i + 1] === '[') {
      // Images are never embedded (tracking and external content). Keep alt text only.
      const closeBracket = raw.indexOf(']', i + 2)
      if (closeBracket > 0 && raw[closeBracket + 1] === '(') {
        const closeParen = raw.indexOf(')', closeBracket + 2)
        if (closeParen > closeBracket) {
          text += raw.slice(i + 2, closeBracket)
          i = closeParen + 1
          continue
        }
      }
    }
    if (ch === '[') {
      const closeBracket = raw.indexOf(']', i + 1)
      if (closeBracket > i + 1 && raw[closeBracket + 1] === '(') {
        const closeParen = raw.indexOf(')', closeBracket + 2)
        if (closeParen > closeBracket) {
          const label = raw.slice(i + 1, closeBracket)
          const target = raw.slice(closeBracket + 2, closeParen)
          const children = parseInline(label, options)
          const checked = sanitizeHref(target, options)
          pushText()
          if (checked.ok) {
            nodes.push({ type: 'link', href: checked.href, external: checked.external, children })
          } else {
            nodes.push(...children)
          }
          i = closeParen + 1
          continue
        }
      }
    }
    if ((ch === '*' && raw[i + 1] === '*') || (ch === '_' && raw[i + 1] === '_')) {
      const marker = ch + ch
      const end = raw.indexOf(marker, i + 2)
      if (end > i + 2) {
        pushText()
        nodes.push({ type: 'strong', children: parseInline(raw.slice(i + 2, end), options) })
        i = end + 2
        continue
      }
    }
    if (ch === '*' || (ch === '_' && !/[A-Za-z0-9]/.test(raw[i - 1] ?? '') && !/[A-Za-z0-9]/.test(raw[i + 1] ?? ''))) {
      const end = raw.indexOf(ch, i + 1)
      if (end > i + 1) {
        pushText()
        nodes.push({ type: 'em', children: parseInline(raw.slice(i + 1, end), options) })
        i = end + 1
        continue
      }
    }
    if (ch === '&') {
      const entity = /^&(?:#\d{1,7}|#x[0-9A-Fa-f]{1,6}|[A-Za-z][A-Za-z0-9]{1,31});/.exec(raw.slice(i))
      if (entity) {
        text += entity[0]
        i += entity[0].length
        continue
      }
    }
    text += ch
    i += 1
  }
  pushText()
  return nodes
}

function splitTableRow(line: string): string[] {
  let value = line.trim()
  if (value.startsWith('|')) value = value.slice(1)
  if (value.endsWith('|')) value = value.slice(0, -1)
  const cells: string[] = []
  let current = ''
  for (let i = 0; i < value.length; i += 1) {
    const ch = value[i] ?? ''
    if (ch === '\\' && value[i + 1] === '|') {
      current += '|'
      i += 1
    } else if (ch === '|') {
      cells.push(current.trim())
      current = ''
    } else {
      current += ch
    }
  }
  cells.push(current.trim())
  return cells
}

const TABLE_SEPARATOR = /^\s*\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)+\|?\s*$/
const UNORDERED_ITEM = /^\s{0,3}[-*+]\s+(.*)$/
const ORDERED_ITEM = /^\s{0,3}\d+[.)]\s+(.*)$/

function isBlockStart(lines: string[], index: number): boolean {
  const line = lines[index] ?? ''
  const next = lines[index + 1] ?? ''
  return (
    /^#{1,6}\s+/.test(line) ||
    /^```|^~~~/.test(line) ||
    /^\s{0,3}>/.test(line) ||
    UNORDERED_ITEM.test(line) ||
    ORDERED_ITEM.test(line) ||
    /^\s*([-*_])\s*(\1\s*){2,}$/.test(line) ||
    (line.includes('|') && TABLE_SEPARATOR.test(next))
  )
}

export function parseBlocks(markdown: string, options: MarkdownOptions = {}): BlockNode[] {
  const lines = markdown.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').split('\n')
  const blocks: BlockNode[] = []
  let i = 0
  while (i < lines.length) {
    const line = lines[i] ?? ''
    if (!line.trim()) {
      i += 1
      continue
    }
    const fence = /^(```+|~~~+)\s*([A-Za-z0-9_+-]*)/.exec(line)
    if (fence) {
      const marker = fence[1] ?? '```'
      const lang = (fence[2] ?? '').slice(0, 24)
      const codeLines: string[] = []
      i += 1
      while (i < lines.length && !(lines[i] ?? '').trimStart().startsWith(marker)) {
        codeLines.push(lines[i] ?? '')
        i += 1
      }
      if (i < lines.length) i += 1
      blocks.push({ type: 'code', lang, value: codeLines.join('\n') })
      continue
    }
    const heading = /^(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line)
    if (heading) {
      const rawLevel = (heading[1] ?? '#').length
      const level: 2 | 3 | 4 = rawLevel <= 2 ? 2 : rawLevel === 3 ? 3 : 4
      blocks.push({ type: 'heading', level, children: parseInline(heading[2] ?? '', options) })
      i += 1
      continue
    }
    if (/^\s*([-*_])\s*(\1\s*){2,}$/.test(line)) {
      blocks.push({ type: 'hr' })
      i += 1
      continue
    }
    if (line.includes('|') && TABLE_SEPARATOR.test(lines[i + 1] ?? '')) {
      const header = splitTableRow(line).map((cell) => parseInline(cell, options))
      i += 2
      const rows: InlineNode[][][] = []
      while (i < lines.length && (lines[i] ?? '').includes('|') && (lines[i] ?? '').trim()) {
        const cells = splitTableRow(lines[i] ?? '')
        rows.push(cells.map((cell) => parseInline(cell, options)))
        i += 1
      }
      const width = header.length
      const normalizedRows = rows.map((row) => {
        const next = row.slice(0, width)
        while (next.length < width) next.push([{ type: 'text', value: '' }])
        return next
      })
      blocks.push({ type: 'table', header, rows: normalizedRows })
      continue
    }
    if (/^\s{0,3}>/.test(line)) {
      const inner: string[] = []
      while (i < lines.length && /^\s{0,3}>/.test(lines[i] ?? '')) {
        inner.push((lines[i] ?? '').replace(/^\s{0,3}>\s?/, ''))
        i += 1
      }
      blocks.push({ type: 'blockquote', blocks: parseBlocks(inner.join('\n'), options) })
      continue
    }
    if (UNORDERED_ITEM.test(line) || ORDERED_ITEM.test(line)) {
      const ordered = ORDERED_ITEM.test(line)
      const pattern = ordered ? ORDERED_ITEM : UNORDERED_ITEM
      const items: InlineNode[][] = []
      while (i < lines.length) {
        const current = lines[i] ?? ''
        const match = pattern.exec(current)
        if (!match) break
        let content = match[1] ?? ''
        i += 1
        while (
          i < lines.length &&
          (lines[i] ?? '').trim() &&
          !pattern.test(lines[i] ?? '') &&
          !isBlockStart(lines, i) &&
          /^\s+/.test(lines[i] ?? '')
        ) {
          content += ' ' + (lines[i] ?? '').trim()
          i += 1
        }
        items.push(parseInline(content, options))
        if (i < lines.length && !(lines[i] ?? '').trim()) {
          let look = i
          while (look < lines.length && !(lines[look] ?? '').trim()) look += 1
          if (look < lines.length && pattern.test(lines[look] ?? '')) {
            i = look
          } else {
            break
          }
        }
      }
      blocks.push({ type: 'list', ordered, items })
      continue
    }
    const paragraph: string[] = [line.trim()]
    i += 1
    while (i < lines.length && (lines[i] ?? '').trim() && !isBlockStart(lines, i)) {
      paragraph.push((lines[i] ?? '').trim())
      i += 1
    }
    blocks.push({ type: 'paragraph', children: parseInline(paragraph.join(' '), options) })
  }
  return blocks
}

function renderInline(nodes: InlineNode[]): string {
  return nodes
    .map((node) => {
      switch (node.type) {
        case 'text':
          return escapeHtml(node.value)
        case 'code':
          return `<code>${escapeHtml(node.value)}</code>`
        case 'strong':
          return `<strong>${renderInline(node.children)}</strong>`
        case 'em':
          return `<em>${renderInline(node.children)}</em>`
        case 'link': {
          const rel = node.external ? ' rel="noopener noreferrer nofollow"' : ''
          return `<a href="${escapeHtml(node.href)}"${rel}>${renderInline(node.children)}</a>`
        }
      }
    })
    .join('')
}

function renderBlocks(blocks: BlockNode[]): string {
  return blocks
    .map((block) => {
      switch (block.type) {
        case 'heading':
          return `<h${block.level}>${renderInline(block.children)}</h${block.level}>`
        case 'paragraph':
          return `<p>${renderInline(block.children)}</p>`
        case 'list': {
          const tag = block.ordered ? 'ol' : 'ul'
          const items = block.items.map((item) => `<li>${renderInline(item)}</li>`).join('')
          return `<${tag}>${items}</${tag}>`
        }
        case 'code': {
          const cls = block.lang ? ` class="language-${escapeHtml(block.lang)}"` : ''
          return `<pre><code${cls}>${escapeHtml(block.value)}</code></pre>`
        }
        case 'table': {
          const head = block.header.map((cell) => `<th scope="col">${renderInline(cell)}</th>`).join('')
          const body = block.rows
            .map((row) => `<tr>${row.map((cell) => `<td>${renderInline(cell)}</td>`).join('')}</tr>`)
            .join('')
          return `<div class="table-wrap"><table><thead><tr>${head}</tr></thead><tbody>${body}</tbody></table></div>`
        }
        case 'blockquote':
          return `<blockquote>${renderBlocks(block.blocks)}</blockquote>`
        case 'hr':
          return '<hr>'
      }
    })
    .join('\n')
}

export function renderMarkdownToHtml(markdown: string, options: MarkdownOptions = {}): string {
  return renderBlocks(parseBlocks(markdown, options))
}

export function inlineToPlainText(nodes: InlineNode[]): string {
  return nodes
    .map((node) => {
      switch (node.type) {
        case 'text':
        case 'code':
          return node.value
        case 'strong':
        case 'em':
        case 'link':
          return inlineToPlainText(node.children)
      }
    })
    .join('')
}

function blockToPlainText(block: BlockNode): string {
  switch (block.type) {
    case 'heading':
    case 'paragraph':
      return inlineToPlainText(block.children)
    case 'list':
      return block.items.map((item) => inlineToPlainText(item)).join(' ')
    case 'code':
      return block.value
    case 'table':
      return [...block.header, ...block.rows.flat()].map((cell) => inlineToPlainText(cell)).join(' ')
    case 'blockquote':
      return block.blocks.map(blockToPlainText).join(' ')
    case 'hr':
      return ''
  }
}

export function markdownToPlainText(markdown: string, options: MarkdownOptions = {}): string {
  return parseBlocks(markdown, options).map(blockToPlainText).join(' ').replace(/\s+/g, ' ').trim()
}

export type PreviewItem = {
  text: string
  prioritized: boolean
}

export type RenderedNote = {
  html: string
  plainText: string
  previewItems: PreviewItem[]
  hasBody: boolean
}

const WARNING_HEADING = /(перед обновлением|предупрежд|важно|внимание|breaking|before updat)/i

export function extractPreviewItems(blocks: BlockNode[]): PreviewItem[] {
  const warningItems: PreviewItem[] = []
  const normalItems: PreviewItem[] = []
  let section = ''
  for (const block of blocks) {
    if (block.type === 'heading') {
      section = inlineToPlainText(block.children)
      continue
    }
    if (block.type === 'list') {
      for (const item of block.items) {
        const text = inlineToPlainText(item).trim()
        if (!text) continue
        if (WARNING_HEADING.test(section)) warningItems.push({ text, prioritized: true })
        else normalItems.push({ text, prioritized: false })
      }
    }
  }
  const selected = [...warningItems, ...normalItems].slice(0, 3)
  if (selected.length > 0) return selected
  const firstParagraph = blocks.find((block) => block.type === 'paragraph')
  if (firstParagraph && firstParagraph.type === 'paragraph') {
    const text = inlineToPlainText(firstParagraph.children).trim()
    if (text) return [{ text, prioritized: false }]
  }
  return []
}

export function renderNote(markdown: string, options: MarkdownOptions = {}): RenderedNote {
  const source = markdown.trim()
  const blocks = parseBlocks(source, options)
  return {
    html: renderBlocks(blocks),
    plainText: markdownToPlainText(source, options),
    previewItems: extractPreviewItems(blocks),
    hasBody: blocks.length > 0,
  }
}
