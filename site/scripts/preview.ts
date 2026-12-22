import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs'
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http'
import { extname, resolve, sep } from 'node:path'
import { DIST_DIR, GENERATED_DIR, SITE_ROOT } from './lib/build-env'
import { normalizeBase, validateOrigin } from '../src/lib/config'

const MIME: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.ttf': 'font/ttf',
  '.xml': 'application/xml; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
  '.map': 'application/json; charset=utf-8',
}

export type PreviewOptions = {
  root?: string
  base?: string
  origin?: string
  port?: number
  quiet?: boolean
}

function readMeta(): { origin: string; base: string } | null {
  const path = resolve(GENERATED_DIR, 'build-meta.json')
  if (!existsSync(path)) return null
  const raw = JSON.parse(readFileSync(path, 'utf8')) as { origin: string; base: string }
  return { origin: raw.origin, base: raw.base }
}

export function startPreviewServer(options: PreviewOptions = {}): Promise<{ server: Server; url: string; origin: string; base: string; port: number }> {
  const meta = readMeta()
  const root = resolve(options.root ?? DIST_DIR)
  if (!existsSync(resolve(root, 'index.html'))) {
    return Promise.reject(new Error(`Нет собранного сайта в ${root}. Сначала выполните сборку.`))
  }
  const base = normalizeBase(options.base ?? process.env.SITE_BASE ?? meta?.base ?? '/briskmic/')
  const originRaw = options.origin ?? process.env.SITE_ORIGIN ?? meta?.origin ?? 'http://127.0.0.1:4173'
  const origin = validateOrigin(originRaw, { allowLocalHttp: true })
  const parsed = new URL(origin)
  const port = options.port ?? (parsed.port ? Number(parsed.port) : parsed.protocol === 'https:' ? 443 : 80)
  const notFoundFile = resolve(root, '404.html')

  const handler = (req: IncomingMessage, res: ServerResponse): void => {
    try {
      const method = req.method ?? 'GET'
      if (method !== 'GET' && method !== 'HEAD') {
        res.writeHead(405, { 'content-type': 'text/plain; charset=utf-8', allow: 'GET, HEAD' })
        res.end('Method Not Allowed')
        return
      }
      const rawUrl = req.url ?? '/'
      if (!rawUrl.startsWith('/')) {
        res.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' })
        res.end('Bad Request')
        return
      }
      const urlPath = decodeURIComponent(rawUrl.split('?')[0] ?? '/')
      if (urlPath.includes('\0') || urlPath.includes('\\') || urlPath.split('/').some((part) => part === '..')) {
        res.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' })
        res.end('Bad Request')
        return
      }
      if (!urlPath.startsWith(base)) {
        sendNotFound(req, res, notFoundFile)
        return
      }
      let relative = urlPath.slice(base.length)
      if (relative === '') relative = 'index.html'
      let filePath = resolve(root, relative)
      if (!filePath.startsWith(root + sep) && filePath !== root) {
        res.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' })
        res.end('Bad Request')
        return
      }
      if (existsSync(filePath) && statSync(filePath).isDirectory()) {
        filePath = resolve(filePath, 'index.html')
      }
      if (!existsSync(filePath) && !extname(relative)) {
        const withHtml = resolve(root, `${relative}.html`)
        if (existsSync(withHtml)) filePath = withHtml
      }
      if (!existsSync(filePath) || !statSync(filePath).isFile()) {
        sendNotFound(req, res, notFoundFile)
        return
      }
      const status = 200
      const headers: Record<string, string | number> = {
        'content-type': MIME[extname(filePath).toLowerCase()] ?? 'application/octet-stream',
        'content-length': statSync(filePath).size,
        'cache-control': 'no-store',
        'x-content-type-options': 'nosniff',
        'referrer-policy': 'strict-origin-when-cross-origin',
      }
      res.writeHead(status, headers)
      if (method === 'HEAD') {
        res.end()
        return
      }
      createReadStream(filePath).pipe(res)
    } catch (error) {
      res.writeHead(500, { 'content-type': 'text/plain; charset=utf-8' })
      res.end(`Internal Server Error: ${(error as Error).message}`)
    }
  }

  function sendNotFound(req: IncomingMessage, res: ServerResponse, notFoundFile: string): void {
    if (!existsSync(notFoundFile)) {
      res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' })
      res.end('404 Not Found')
      return
    }
    const body = readFileSync(notFoundFile)
    res.writeHead(404, {
      'content-type': 'text/html; charset=utf-8',
      'content-length': body.byteLength,
      'cache-control': 'no-store',
      'x-content-type-options': 'nosniff',
    })
    if (req.method === 'HEAD') res.end()
    else res.end(body)
  }

  const server = createServer(handler)
  return new Promise((resolvePromise, reject) => {
    server.once('error', reject)
    server.listen(port, parsed.hostname, () => {
      const address = server.address()
      const actualPort = typeof address === 'object' && address ? address.port : port
      const url = `${parsed.protocol}//${parsed.hostname}:${actualPort}${base}`
      if (!options.quiet) console.log(`[preview] ${url}`)
      resolvePromise({ server, url, origin: `${parsed.protocol}//${parsed.hostname}:${actualPort}`, base, port: actualPort })
    })
  })
}

async function main(): Promise<void> {
  try {
    await startPreviewServer({})
  } catch (error) {
    console.error(`[preview] ОШИБКА: ${(error as Error).message}`)
    process.exit(1)
  }
}

if (process.argv[1] && resolve(process.argv[1]) === resolve(SITE_ROOT, 'scripts/preview.ts')) {
  void main()
}
