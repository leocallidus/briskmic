import { chromium } from '@playwright/test'
import { startPreviewServer } from './preview'

type Run = { lcp: number; cls: number; fcp: number; lcpElement: string }

async function main(): Promise<void> {
  const { server, url } = await startPreviewServer({ quiet: true })
  const browser = await chromium.launch()
  const runs: Run[] = []
  for (let i = 0; i < 3; i += 1) {
    const context = await browser.newContext({
      viewport: { width: 390, height: 844 },
      deviceScaleFactor: 2,
      isMobile: true,
      hasTouch: true,
      reducedMotion: 'reduce',
    })
    const page = await context.newPage()
    await page.addInitScript(() => {
      const w = window as unknown as { __vitals?: { lcp: number; cls: number; lcpElement: string } }
      w.__vitals = { lcp: 0, cls: 0, lcpElement: '' }
      try {
        new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) {
            const e = entry as PerformanceEntry & { element?: Element; url?: string }
            if (entry.startTime > w.__vitals!.lcp) {
              w.__vitals!.lcp = entry.startTime
              w.__vitals!.lcpElement = e.element ? `${e.element.tagName.toLowerCase()}${e.element.id ? '#' + e.element.id : ''}` : (e.url ?? '')
            }
          }
        }).observe({ type: 'largest-contentful-paint', buffered: true })
        new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) {
            const shift = entry as PerformanceEntry & { hadRecentInput?: boolean; value?: number }
            if (!shift.hadRecentInput) w.__vitals!.cls += shift.value ?? 0
          }
        }).observe({ type: 'layout-shift', buffered: true })
      } catch {
        /* PerformanceObserver недоступен */
      }
    })
    const cdp = await context.newCDPSession(page)
    await cdp.send('Network.enable')
    await cdp.send('Network.emulateNetworkConditions', {
      offline: false,
      latency: 70,
      downloadThroughput: (1.6 * 1024 * 1024) / 8,
      uploadThroughput: (750 * 1024) / 8,
    })
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 })
    await page.goto(url, { waitUntil: 'load' })
    await page.waitForTimeout(2500)
    const result = await page.evaluate(() => {
      const w = window as unknown as { __vitals?: { lcp: number; cls: number; lcpElement: string } }
      const fcpEntry = performance.getEntriesByName('first-contentful-paint')[0]
      return {
        lcp: Math.round(w.__vitals?.lcp ?? 0),
        cls: Number((w.__vitals?.cls ?? 0).toFixed(4)),
        fcp: Math.round(fcpEntry?.startTime ?? 0),
        lcpElement: w.__vitals?.lcpElement ?? '',
      }
    })
    runs.push(result)
    await context.close()
  }
  await browser.close()
  server.close()
  const sorted = [...runs].sort((a, b) => a.lcp - b.lcp)
  const median = sorted[1] as Run
  console.log(JSON.stringify({ environment: 'Chromium Playwright 1.66.1, 390x844 @2x, CPU 4x slowdown, network 1.6 Mbps/70 ms (Fast 3G-like), local preview', runs, medianLcpMs: median.lcp, maxCls: Math.max(...runs.map((r) => r.cls)) }, null, 2))
}

main().catch((error) => {
  console.error(error)
  process.exit(1)
})
