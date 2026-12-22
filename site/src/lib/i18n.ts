export const ACTIVE_LOCALES = ['ru'] as const
export type ActiveLocale = (typeof ACTIVE_LOCALES)[number]
/** Переключатель языка скрыт, пока активна только русская редакция. */
export const SHOW_LANGUAGE_SWITCH = ACTIVE_LOCALES.length > 1

export const MESSAGES = {
  ru: {
    'nav.download': 'Скачать',
    'nav.connect': 'Как подключить',
    'nav.changes': 'Изменения',
    'nav.guide': 'Руководство',
    'nav.github': 'GitHub',
    'nav.menu': 'Меню',
    'nav.skip': 'К содержимому',
    'nav.themeToggle': 'Переключить тему',
    'hero.kicker': 'briskmic для Linux и Android',
    'hero.title': 'Телефон как микрофон или колонки для Linux',
    'hero.lead': 'Говорите в микрофон Android во время звонка или слушайте на телефоне звук из плеера. Соедините устройства по Wi-Fi или USB.',
    'hero.primaryReady': 'Скачать для Linux',
    'hero.primaryUnavailable': 'Открыть руководство',
    'hero.secondaryReady': 'Быстрый старт',
    'hero.secondaryUnavailable': 'Статус пакетов',
    'hero.requirements': 'Понадобятся Linux x86-64 с PipeWire и приложение briskmic на Android 10+.',
    'hero.illustrationLabel': 'Схема направлений звука',
  },
  en: {
    'nav.download': 'Download',
    'nav.connect': 'How to connect',
    'nav.changes': 'Changes',
    'nav.guide': 'Guide',
    'nav.github': 'GitHub',
    'nav.menu': 'Menu',
    'nav.skip': 'Skip to content',
    'nav.themeToggle': 'Toggle theme',
    'hero.kicker': 'briskmic for Linux and Android',
    'hero.title': 'Use your phone as a microphone or speakers for Linux',
    'hero.lead': 'Talk into the Android microphone during a call or play your player audio on the phone. Connect the devices over Wi-Fi or USB.',
    'hero.primaryReady': 'Download for Linux',
    'hero.primaryUnavailable': 'Open the guide',
    'hero.secondaryReady': 'Quick start',
    'hero.secondaryUnavailable': 'Package status',
    'hero.requirements': 'Requires Linux x86-64 with PipeWire and the briskmic app on Android 10+.',
    'hero.illustrationLabel': 'Audio directions diagram',
  },
} as const

export type MessageKey = keyof (typeof MESSAGES)['ru']

export function t(locale: ActiveLocale, key: MessageKey): string {
  return MESSAGES[locale][key]
}

export const DEFAULT_LOCALE: ActiveLocale = 'ru'
