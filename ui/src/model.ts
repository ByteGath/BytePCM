/** The UI groups catalog records by stable metadata rather than their position. */
export type Page = 'albums' | 'songs' | 'artists' | 'genres' | 'folders' | 'favorites' | 'playlist'
export interface Location {
  page: Page
  key?: string
  playlist?: number
}
export interface Track {
  id: number
  title: string
  artist: string
  album: string
  album_artist: string
  genre: string
  year: number | null
  track_no: number | null
  disc_no: number | null
  duration_ms: number
  artwork: string | null
  favorite: boolean
  path: string
  missing: boolean
  copies: number
  added: number
  last_played: number | null
  play_count: number
}
export interface Group {
  name: string
  sub: string
  tracks: Track[]
  key: string
  cover: Track
}
export interface Playlist {
  id: number
  name: string
  items: number[]
}
export interface Library {
  tracks: Track[]
  playlists: Playlist[]
  roots: string[]
}
export interface Settings {
  theme: 'dark' | 'light' | 'system'
  accent: string
  scale: number
  panel: 'now' | 'queue' | 'closed' | 'lyrics'
  layout: 'grid' | 'list'
  sort: 'recent' | 'name' | 'artist' | 'year' | 'plays'
}
export interface Session {
  volume: number
  position_ms: number
  duration_ms: number
  playing: boolean
  loading: boolean
  media_keys: boolean
  queue: { items: number[]; index: number | null; shuffle: boolean; repeat: 'off' | 'one' | 'all' }
}
export interface Line {
  at_ms: number | null
  text: string
}
export interface Report {
  added: number
  skipped: number
  unchanged: number
  updated: number
  missing: number
  duplicates: number
  seen: number
  issues: string[]
}
export const esc = (s: string | number) =>
  String(s).replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!,
  )
export const pathParts = (p: string) => p.split(/[/\\]/)
export function parentFolder(p: string): string {
  return p.slice(0, Math.max(0, p.lastIndexOf('/'), p.lastIndexOf('\\'))) || '/'
}
export function duration(ms: number): string {
  const n = Math.max(0, Math.floor(ms / 1000)),
    hours = Math.floor(n / 3600)
  const mins = Math.floor(n / 60) % 60
  return (
    (hours ? hours + ':' + String(mins).padStart(2, '0') : String(mins)) +
    ':' +
    String(n % 60).padStart(2, '0')
  )
}
export const quantity = (n: number, s: string) => `${n.toLocaleString()} ${s}${n === 1 ? '' : 's'}`
export function activeLine(lines: Line[], ms: number): number {
  let lo = 0,
    hi = lines.length
  while (lo < hi) {
    const mid = (lo + hi) >>> 1,
      t = lines[mid].at_ms
    if (t !== null && t <= ms) lo = mid + 1
    else hi = mid
  }
  return lo - 1
}
export const sortNames = {
  recent: 'Recently added',
  name: 'Name',
  artist: 'Artist',
  year: 'Year',
  plays: 'Most played',
}
const compare = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true })
export const orderByAlbum = (a: Track, b: Track) =>
  (a.disc_no || 1) - (b.disc_no || 1) ||
  (a.track_no ?? 99999) - (b.track_no ?? 99999) ||
  compare.compare(a.title, b.title)
export function sorted(items: Track[], by: Settings['sort']): Track[] {
  return items.slice().sort((a, b) => {
    switch (by) {
      case 'name':
        return compare.compare(a.title, b.title)
      case 'artist':
        return (
          compare.compare(a.artist, b.artist) || compare.compare(a.album, b.album) || orderByAlbum(a, b)
        )
      case 'year':
        return (b.year || 0) - (a.year || 0)
      case 'plays':
        return b.play_count - a.play_count
      default:
        return b.added - a.added || b.id - a.id
    }
  })
}
export function keyFor(t: Track, p: Page): string {
  if (p === 'albums')
    return JSON.stringify([
      t.album_artist,
      t.album,
      t.album === 'Unknown album' ? parentFolder(t.path) : '',
    ])
  if (p === 'genres') return t.genre
  if (p === 'folders') return parentFolder(t.path)
  return t.artist
}
export function groupTracks(tracks: Track[], page: Page, sort: Settings['sort']): Group[] {
  const result = new Map<string, Group>()
  for (const t of sorted(tracks, sort)) {
    const key = keyFor(t, page)
    if (!result.has(key)) {
      const name = page === 'albums' ? t.album : page === 'folders' ? pathParts(key).pop() || key : key
      result.set(key, { key, name, sub: '', tracks: [], cover: t })
    }
    const g = result.get(key)!
    g.tracks.push(t)
    if (!g.cover.artwork && t.artwork) g.cover = t
  }
  const groups = [...result.values()]
  for (const g of groups) {
    if (page === 'albums') {
      g.tracks.sort(orderByAlbum)
      g.sub = g.cover.album_artist
    } else if (page === 'folders') g.sub = g.key
    else g.sub = quantity(g.tracks.length, 'song')
  }
  if (sort === 'name') groups.sort((a, b) => compare.compare(a.name, b.name))
  return groups
}
export function colorSeed(s: string): number {
  let h = 2166136261
  for (const c of s) h = Math.imul(h ^ c.charCodeAt(0), 16777619)
  return (h >>> 0) % 360
}
