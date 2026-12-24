import { api } from './bridge.js'
import { colorSeed, esc, type Track } from './model.js'
import { icon } from './icons.js'

// Decode and send thumbnails only when needed. Keep a small LRU, never source paths.
const cache = new Map<string, Promise<string>>()
const observer = new IntersectionObserver(
  (entries) => {
    for (const e of entries) {
      if (!e.isIntersecting) continue
      const el = e.target as HTMLElement
      observer.unobserve(el)
      const key = el.dataset.cover
      if (!key) continue
      const src = cache.get(key) ?? api.cover(key)
      cache.delete(key)
      cache.set(key, src)
      if (cache.size > 48) cache.delete(cache.keys().next().value!)
      void src
        .then((value) => {
          if (
            !el.isConnected ||
            el.dataset.cover !== key ||
            !value.startsWith('data:image/jpeg;base64,')
          )
            return
          const im = new Image()
          im.alt = ''
          im.decoding = 'async'
          im.src = value
          im.onload = () => {
            if (el.isConnected && el.dataset.cover === key) el.replaceChildren(im)
          }
        })
        .catch(() => cache.delete(key))
    }
  },
  { rootMargin: '160px' },
)
export function cover(t: Track | undefined, size = ''): string {
  const hue = colorSeed(t ? t.album_artist + '|' + t.album : 'BytePCM')
  const key = t?.artwork
  return `<span class="cover ${size}" style="--hue:${hue}" aria-hidden="true" ${key ? 'data-cover="' + esc(key) + '"' : ''}><span class="fallback">${icon('wave', 25)}</span></span>`
}
export function observeCovers(container: ParentNode) {
  container.querySelectorAll<HTMLElement>('[data-cover]').forEach((el) => observer.observe(el))
}
export function replaceContent(el: HTMLElement, markup: string): void {
  el.querySelectorAll('[data-cover]').forEach((x) => observer.unobserve(x))
  el.innerHTML = markup
  observeCovers(el)
}
