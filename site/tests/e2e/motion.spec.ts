import { test, expect } from '@playwright/test'
import { basePath, readMeta } from './helpers'

async function openWithSpies(page: import('@playwright/test').Page): Promise<void> {
  await page.addInitScript(() => {
    const w = window as unknown as { __mediaCalls?: string[] }
    w.__mediaCalls = []
    if (navigator.mediaDevices) {
      const md = navigator.mediaDevices
      const origGum = md.getUserMedia?.bind(md)
      const origEnumerate = md.enumerateDevices?.bind(md)
      md.getUserMedia = async (...args) => {
        w.__mediaCalls!.push('getUserMedia')
        if (origGum) return origGum(...args)
        throw new Error('blocked')
      }
      if (origEnumerate) {
        md.enumerateDevices = async () => {
          w.__mediaCalls!.push('enumerateDevices')
          return origEnumerate()
        }
      }
    }
    const OrigAudioContext = window.AudioContext
    if (OrigAudioContext) {
      window.AudioContext = class extends OrigAudioContext {
        constructor(contextOptions?: AudioContextOptions) {
          super(contextOptions)
          w.__mediaCalls!.push('AudioContext')
        }
      } as typeof AudioContext
    }
    const ww = window as unknown as { __downloads?: number }
    ww.__downloads = 0
    document.addEventListener('download', () => {
      ww.__downloads = (ww.__downloads ?? 0) + 1
    })
    const origClick = HTMLAnchorElement.prototype.click
    HTMLAnchorElement.prototype.click = function patchedClick(this: HTMLAnchorElement) {
      // Перехватываем программные клики только для подсчёта; обычные клики Playwright идут отдельно.
      return origClick.call(this)
    }
  })
}

test('A03/A04: два направления, тайминги импульса, конечный статичный кадр, быстрое переключение без звука и загрузок', async ({ page }) => {
  const base = basePath()
  await openWithSpies(page)
  let downloads = 0
  page.on('download', () => {
    downloads += 1
  })
  await page.goto(base, { waitUntil: 'domcontentloaded' })
  const figure = page.locator('.scene-figure')
  await expect(figure).toHaveAttribute('data-run', /running|done/)
  if ((await figure.getAttribute('data-run')) === 'running') {
    const timings = await page.evaluate(() => {
      const map: Record<string, { delay: number; duration: number }[]> = {}
      for (const anim of document.getAnimations()) {
        if (!(anim instanceof CSSAnimation)) continue
        const timing = anim.effect?.getTiming()
        map[anim.animationName] = map[anim.animationName] ?? []
        map[anim.animationName]!.push({
          delay: Number(timing?.delay ?? 0),
          duration: Number(timing?.duration ?? 0),
        })
      }
      return map
    })
    expect(timings['route-mic']?.[0]).toEqual({ delay: 180, duration: 720 })
    expect(timings['receiver-react']?.[0]).toEqual({ delay: 900, duration: 250 })
    expect(Object.keys(timings)).toEqual(expect.arrayContaining(['route-mic', 'receiver-react', 'envelope-on', 'source-on']))
  }
  await expect(figure).toHaveAttribute('data-run', 'done', { timeout: 3500 })
  await expect(page.locator('#mode-mic')).toBeChecked()
  await expect(page.locator('.scene--mic')).toBeVisible()
  await expect(page.locator('.scene--spk')).toBeHidden()
  await expect(page.locator('.scene-caption--mic')).toContainText('briskmic Microphone')
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0)
  const micTransform = await page.locator('.scene--mic .impulse').evaluate((el) => getComputedStyle(el).transform)
  expect(micTransform).toContain('392')
  expect(micTransform).toContain('238')

  // Переключение на колонки: один новый импульс в обратную сторону.
  await page.getByText('Колонки', { exact: true }).click()
  await expect(page.locator('#mode-spk')).toBeChecked()
  await expect(figure).toHaveAttribute('data-run', /running|done/)
  await expect(page.locator('.scene--spk')).toBeVisible()
  await expect(page.locator('.scene--mic')).toBeHidden()
  await expect(page.locator('.scene-caption--spk')).toBeVisible()
  await expect(page.locator('.scene-caption--mic')).toBeHidden()
  await expect(page.locator('.scene-caption--spk')).toContainText('briskmic Speakers')
  if ((await figure.getAttribute('data-run')) === 'running') {
    const names = await page.evaluate(() => document.getAnimations().map((a) => (a instanceof CSSAnimation ? a.animationName : 'other')))
    expect(names).toContain('route-spk')
    expect(names).not.toContain('route-mic')
  }
  await expect(figure).toHaveAttribute('data-run', 'done', { timeout: 3500 })
  const spkTransform = await page.locator('.scene--spk .impulse').evaluate((el) => getComputedStyle(el).transform)
  expect(spkTransform).toContain('208')
  expect(spkTransform).toContain('238')
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0)

  // Десять быстрых переключений клавиатурой и мышью.
  const scrollBefore = await page.evaluate(() => window.scrollY)
  await page.locator('#mode-mic').focus()
  for (let i = 0; i < 10; i += 1) {
    if (i % 2 === 0) await page.keyboard.press('ArrowRight')
    else await page.getByText('Микрофон', { exact: true }).click()
  }
  // После 10 шагов выбрана «Колонки» (последний шаг — клик «Микрофон»? проверим фактическое состояние).
  const finalMode = await page.locator('input[name="direction"]:checked').getAttribute('value')
  expect(finalMode).toBe('mic')
  await expect(figure).toHaveAttribute('data-run', 'done', { timeout: 3500 })
  await expect(page.locator('.scene--mic')).toBeVisible()
  await expect(page.locator('.scene--spk')).toBeHidden()
  await expect(page.locator('.scene-caption--mic')).toBeVisible()
  const visibleScenes = await page.locator('.scene:visible').count()
  expect(visibleScenes).toBe(1)
  const scrollAfter = await page.evaluate(() => window.scrollY)
  expect(Math.abs(scrollAfter - scrollBefore)).toBeLessThanOrEqual(2)
  const activeInside = await page.evaluate(() => {
    const active = document.activeElement
    return Boolean(active && (active as HTMLElement).closest('#sound-demo'))
  })
  expect(activeInside || (await page.evaluate(() => document.activeElement?.tagName)) === 'BODY').toBe(true)
  expect(await page.evaluate(() => (window as unknown as { __mediaCalls?: string[] }).__mediaCalls ?? [])).toEqual([])
  expect(downloads).toBe(0)
  expect(await page.evaluate(() => (window as unknown as { __downloads?: number }).__downloads ?? 0)).toBe(0)
})

test('A04: уход за экран завершает сцену статичным кадром, возврат не перезапускает эффект', async ({ page }) => {
  const base = basePath()
  await page.goto(base, { waitUntil: 'domcontentloaded' })
  const figure = page.locator('.scene-figure')
  await page.getByText('Колонки', { exact: true }).click()
  await expect(figure).toHaveAttribute('data-run', 'running')
  await page.evaluate(() => document.querySelector('.site-footer')?.scrollIntoView())
  await expect(figure).toHaveAttribute('data-run', 'done')
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0)
  await page.evaluate(() => window.scrollTo(0, 0))
  await page.waitForTimeout(400)
  await expect(figure).toHaveAttribute('data-run', 'done')
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0)
  await expect(page.locator('#mode-spk')).toBeChecked()
  await expect(page.locator('.scene-caption--spk')).toBeVisible()
})

test('A04/E07: prefers-reduced-motion сразу показывает конечный кадр, отключает движение и не мешает переключению и теме', async ({ page }) => {
  const base = basePath()
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto(base, { waitUntil: 'networkidle' })
  const figure = page.locator('.scene-figure')
  await expect(figure).toHaveAttribute('data-run', 'done')
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0)
  await expect(page.locator('.scene--mic')).toBeVisible()
  await expect(page.locator('.scene-caption--mic')).toContainText('briskmic Microphone')
  const transform = await page.locator('.scene--mic .impulse').evaluate((el) => getComputedStyle(el).transform)
  expect(transform).toContain('392')
  await page.getByText('Колонки', { exact: true }).click()
  await expect(page.locator('#mode-spk')).toBeChecked()
  await expect(page.locator('.scene--spk')).toBeVisible()
  await expect(page.locator('.scene-caption--spk')).toBeVisible()
  await expect(figure).toHaveAttribute('data-run', 'done')
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0)
  const transition = await page.locator('.scene-figure').evaluate((el) => getComputedStyle(el).transitionDuration)
  expect(transition === '0s' || transition === '0s, 0s' || transition.startsWith('0s')).toBe(true)
  await page.locator('#theme-toggle').click()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await expect(page.locator('body')).toBeVisible()
})

test('A04/E07: смена prefers-reduced-motion в открытой вкладке останавливает движение', async ({ page }) => {
  const base = basePath()
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await page.goto(base, { waitUntil: 'domcontentloaded' })
  const figure = page.locator('.scene-figure')
  await page.getByText('Колонки', { exact: true }).click()
  await expect(figure).toHaveAttribute('data-run', 'running')
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(figure).toHaveAttribute('data-run', 'done')
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0)
  await expect(page.locator('.scene--spk')).toBeVisible()
})
