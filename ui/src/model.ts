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
interface AlbumCredits {
  inferred: ReadonlyMap<number, string>
  slashNames: ReadonlySet<string>
}

// The catalog falls back to the complete song credit for missing album artists.
// Infer a display credit only when the release itself supplies a matching lead.
// Keep this separate from the track records so song credits and search stay exact.
export function albumCredits(tracks: Track[]): AlbumCredits {
  const releases = new Map<string, Track[]>()
  const slashNames = new Set<string>()
  for (const t of tracks) {
    // A separate album artist corroborated by a longer song credit also
    // identifies the band's solo tracks, even when the release needs no repair.
    const name = t.album_artist
    if (name.includes('/') && name !== t.artist) {
      const first = beforeGuests(t.artist)
      if (
        first === name ||
        (first.startsWith(name) && /^\s*\/\s*[^/\s]/.test(first.slice(name.length)))
      )
        slashNames.add(name)
    }
    if (!t.artwork || !t.year || t.album === 'Unknown album') continue
    const key = JSON.stringify([t.album, t.year, t.artwork])
    const release = releases.get(key)
    if (release) release.push(t)
    else releases.set(key, [t])
  }

  const credits = new Map<number, string>()
  for (const release of releases.values()) {
    if (release.length < 2) continue
    // A shared credit must be a complete existing credit and a prefix of
    // every longer one. Never split a name on punctuation alone.
    let lead = release[0].album_artist
    for (const t of release) {
      if (t.album_artist.length < lead.length) lead = t.album_artist
    }
    if (!lead || lead === 'Unknown artist' || release.every((t) => t.album_artist === lead)) continue

    const positions = new Set<string>()
    const matches = release.every((t) => {
      if (!t.track_no) return false
      const position = JSON.stringify([t.disc_no || 1, t.track_no])
      if (positions.has(position)) return false
      positions.add(position)
      if (t.album_artist === lead) return true
      if (t.album_artist !== t.artist || !t.artist.startsWith(lead)) return false
      return creditSuffix.test(t.artist.slice(lead.length))
    })
    if (matches) {
      for (const t of release) credits.set(t.id, lead)
    }
  }
  // A song without artwork or numbering can belong to an existing album too.
  // A partial match rules out that lead and title, leaving other artists alone.
  if (credits.size && credits.size < tracks.length) {
    const unmatched = new Set<string>()
    const partial = new Set<string>()
    const leadKey = (t: Track) => JSON.stringify([t.album, credits.get(t.id)])
    for (const t of tracks) {
      if (!credits.has(t.id)) unmatched.add(keyFor(t, 'albums'))
    }
    for (const t of tracks) {
      if (credits.has(t.id) && unmatched.has(keyFor(t, 'albums'))) partial.add(leadKey(t))
    }
    if (partial.size) {
      for (const t of tracks) if (credits.has(t.id) && partial.has(leadKey(t))) credits.delete(t.id)
    }
  }
  for (const name of credits.values()) if (name.includes('/')) slashNames.add(name)
  return { inferred: credits, slashNames }
}

const creditSuffix = /^(?:\s*[/;]\s*|\s+(?:feat\.?|ft\.?|featuring)\s+)\S/i

function beforeGuests(full: string): string {
  return full.split(/;\s*(?=\S)|\s+[\[(]?(?:feat\.?|ft\.?|featuring)\s+(?=\S)/i, 1)[0].trim()
}

// Only the Artists view uses this label. Keep the complete credit on the song
// so searching for a guest and opening track information still work.
function leadArtist(t: Track, credits?: AlbumCredits): string {
  const full = t.artist.trim() || 'Unknown artist'
  const first = beforeGuests(full)
  if (!first) return full
  if (!first.includes('/')) return first

  // Match whole credit boundaries, longest first. A known band can also
  // appear on a single with no album artist of its own.
  const lead = credits?.inferred.get(t.id) ?? (t.album_artist !== t.artist ? t.album_artist : undefined)
  for (let end = first.length; end > 0; end = first.lastIndexOf('/', end - 1)) {
    const candidate = first.slice(0, end).trimEnd()
    if (candidate && (candidate === lead || credits?.slashNames.has(candidate))) return candidate
  }

  // Preserve short slash initials, even if followed by another credit.
  const initials = first.match(/^[A-Z]{1,2}\/[A-Z]{2}(?=$|\s*\/)/)
  if (initials) return initials[0]
  const slash = first.indexOf('/')
  if (slash === 0 || !/^\s*[^/\s]/.test(first.slice(slash + 1))) return first
  return first.slice(0, slash).trimEnd()
}

export function keyFor(t: Track, p: Page, credits?: AlbumCredits): string {
  if (p === 'artists') return leadArtist(t, credits)
  if (p === 'albums') {
    // Retain the evidence used to group these songs across different editions.
    const lead = credits?.inferred.get(t.id)
    if (lead) return JSON.stringify([lead, t.album, t.year, t.artwork])
    return JSON.stringify([
      t.album_artist,
      t.album,
      t.album === 'Unknown album' ? parentFolder(t.path) : '',
    ])
  }
  if (p === 'genres') return t.genre
  if (p === 'folders') return parentFolder(t.path)
  return t.artist
}
export function groupTracks(
  tracks: Track[],
  page: Page,
  sort: Settings['sort'],
  credits = page === 'albums' || page === 'artists' ? albumCredits(tracks) : undefined,
): Group[] {
  const result = new Map<string, Group>()
  for (const t of sorted(tracks, sort)) {
    const key = keyFor(t, page, credits)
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
      g.sub = credits?.inferred.get(g.cover.id) ?? g.cover.album_artist
    } else if (page === 'folders') g.sub = g.key
    else g.sub = quantity(g.tracks.length, 'song')
  }
  if (sort === 'name' || (page === 'artists' && sort === 'artist'))
    groups.sort((a, b) => compare.compare(a.name, b.name))
  return groups
}
export function colorSeed(s: string): number {
  let h = 2166136261
  for (const c of s) h = Math.imul(h ^ c.charCodeAt(0), 16777619)
  return (h >>> 0) % 360
}
