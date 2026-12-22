// Небольшой клиентский сценарий: тема, липкая шапка, копирование суммы, демонстрация звука.
// Сайт не обращается к микрофону, камере, USB, звуку и GitHub API.

function setupTheme(): void {
  const root = document.documentElement
  const toggle = document.getElementById('theme-toggle')
  if (!toggle) return
  const media = window.matchMedia('(prefers-color-scheme: dark)')
  const stored = (() => {
    try {
      return localStorage.getItem('briskmic-theme')
    } catch {
      return null
    }
  })()
  let explicit: 'light' | 'dark' | null = stored === 'light' || stored === 'dark' ? stored : null
  const effective = (): 'light' | 'dark' => {
    if (explicit) return explicit
    return media.matches ? 'dark' : 'light'
  }
  const syncLabel = (): void => {
    const current = effective()
    toggle.setAttribute('aria-label', current === 'dark' ? 'Переключить на светлую тему' : 'Переключить на тёмную тему')
    toggle.setAttribute('title', current === 'dark' ? 'Светлая тема' : 'Тёмная тема')
  }
  const apply = (): void => {
    if (explicit) root.setAttribute('data-theme', explicit)
    else root.removeAttribute('data-theme')
    syncLabel()
  }
  apply()
  toggle.addEventListener('click', () => {
    explicit = effective() === 'dark' ? 'light' : 'dark'
    try {
      localStorage.setItem('briskmic-theme', explicit)
    } catch {
      /* тема всё равно применится до перезагрузки */
    }
    apply()
  })
  media.addEventListener('change', () => {
    if (!explicit) apply()
  })
}

function setupHeader(): void {
  const header = document.getElementById('site-header')
  if (!header) return
  const update = (): void => {
    header.classList.toggle('is-scrolled', window.scrollY > 8)
  }
  update()
  window.addEventListener('scroll', update, { passive: true })

  const menu = header.querySelector<HTMLDetailsElement>('.mobile-menu')
  if (!menu) return
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && menu.open) {
      menu.open = false
      menu.querySelector('summary')?.focus()
    }
  })
  document.addEventListener('click', (event) => {
    if (menu.open && event.target instanceof Node && !menu.contains(event.target)) menu.open = false
  })
  menu.querySelectorAll('a').forEach((link) => {
    link.addEventListener('click', () => {
      menu.open = false
    })
  })
}

function setupCopyButtons(): void {
  document.querySelectorAll<HTMLButtonElement>('[data-copy-target]').forEach((button) => {
    const targetId = button.dataset.copyTarget
    if (!targetId) return
    const target = document.getElementById(targetId)
    const status = document.getElementById(button.dataset.copyStatus ?? '')
    if (!target || !status) return
    const value = (target.textContent ?? '').trim()
    let timeout: number | undefined
    const announce = (message: string): void => {
      status.textContent = message
      if (timeout) window.clearTimeout(timeout)
      timeout = window.setTimeout(() => {
        status.textContent = ''
      }, 5000)
    }
    button.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(value)
        announce('Сумма скопирована')
      } catch {
        const range = document.createRange()
        range.selectNodeContents(target)
        const selection = window.getSelection()
        selection?.removeAllRanges()
        selection?.addRange(range)
        announce('Выделите сумму и скопируйте её вручную')
      }
    })
  })
}

function setupAudioDemo(): void {
  const fieldset = document.getElementById('sound-demo')
  const figure = fieldset?.querySelector<HTMLElement>('.scene-figure')
  if (!fieldset || !figure) return
  const radios = Array.from(fieldset.querySelectorAll<HTMLInputElement>('input[name="direction"]'))
  const motion = window.matchMedia('(prefers-reduced-motion: reduce)')
  const timers = new Map<Element, number>()
  let intersects = true
  let ready = false

  const clearTimer = (): void => {
    const timer = timers.get(figure)
    if (timer) window.clearTimeout(timer)
    timers.delete(figure)
  }

  const finish = (): void => {
    clearTimer()
    figure.dataset.run = 'done'
    try {
      figure.getAnimations({ subtree: true }).forEach((animation) => animation.cancel())
    } catch {
      /* getAnimations недоступен — конечный кадр задаёт CSS */
    }
  }

  const shouldAnimate = (): boolean => ready && intersects && !document.hidden && !motion.matches

  const start = (): void => {
    clearTimer()
    if (!shouldAnimate()) {
      finish()
      return
    }
    // Перезапуск с первого кадра без накопления старых импульсов.
    figure.dataset.run = 'pending'
    void figure.offsetWidth
    window.requestAnimationFrame(() => {
      if (!shouldAnimate()) {
        finish()
        return
      }
      figure.dataset.run = 'running'
      const timer = window.setTimeout(finish, 1320)
      timers.set(figure, timer)
    })
  }

  const observer =
    'IntersectionObserver' in window
      ? new IntersectionObserver(
          (entries) => {
            const entry = entries[0]
            if (!entry) return
            intersects = entry.isIntersecting
            if (!ready) {
              ready = true
              if (intersects) start()
              else finish()
              return
            }
            if (!intersects) finish()
          },
          { threshold: 0.2 },
        )
      : null
  observer?.observe(figure)
  if (!observer) {
    ready = true
    start()
  }

  radios.forEach((radio) => {
    radio.addEventListener('change', () => {
      if (!radio.checked) return
      start()
    })
  })

  motion.addEventListener('change', () => {
    if (motion.matches) finish()
    else start()
  })

  document.addEventListener('visibilitychange', () => {
    if (document.hidden) finish()
  })

  figure.addEventListener('animationend', (event) => {
    const target = event.target as Element | null
    if (!target) return
    if (target.classList.contains('receiver-pulse') || target.classList.contains('impulse')) finish()
  })
}

setupTheme()
setupHeader()
setupCopyButtons()
setupAudioDemo()
