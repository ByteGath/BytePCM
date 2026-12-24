import { api, listen, type Control } from './bridge.js'
import { cover, observeCovers, replaceContent } from './art.js'
import { icon } from './icons.js'
import * as render from './view.js'
import {
  activeLine,
  albumCredits,
  duration,
  esc,
  groupTracks,
  keyFor,
  pathParts,
  quantity,
  sorted,
  type Group,
  type Library,
  type Line,
  type Location,
  type Page,
  type Report,
  type Session,
  type Settings,
  type Track,
} from './model.js'

const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector<T>(s)!
const app = $('#app')
const modal = $<HTMLDialogElement>('#modal')
app.innerHTML = render.shell()
const search = $<HTMLInputElement>('#search')
const work = $('#work')
const panel = $('#playing')
const seek = $<HTMLInputElement>('#seek')
const volume = $<HTMLInputElement>('#volume')
const { button, glyph, modalAction } = render
const scheme = matchMedia('(prefers-color-scheme: dark)')
const clock = (t: Track) => duration(t.duration_ms)
let library: Library = { tracks: [], playlists: [], roots: [] }
let tracks = new Map<number, Track>()
let credits = new Map<number, string>()
let session: Session = {
  volume: 0.65,
  position_ms: 0,
  duration_ms: 0,
  playing: false,
  loading: false,
  media_keys: false,
  queue: { items: [], index: null, shuffle: false, repeat: 'off' },
}
let prefs: Settings = {
  theme: 'dark',
  accent: '#ff895f',
  scale: 100,
  panel: 'now',
  layout: 'grid',
  sort: 'recent',
}
let page: Location = { page: 'albums' }
let back: Location[] = [],
  forward: Location[] = []
let filtered: Set<number> | null = null
let rows: Track[] = [],
  groups: Group[] = []
let queryId = 0,
  libraryId = 0,
  savedAt = 0,
  searchTimer = 0,
  messageTimer = 0
let seeking = false,
  changingVolume = false,
  previousVolume = 0.65,
  displayed = 0
let scanning = false,
  latestReport: Report | undefined
const compactLayout = matchMedia('(max-width: 1040px)')
let showOverlay = false
let loadedLyrics: Line[] = [],
  lyricsFor: number | undefined,
  lyricIndex = -1
let manualLyricScroll = 0,
  lyricQuery = 0
const current = () =>
  session.queue.index === null ? undefined : session.queue.items[session.queue.index]
const track = () => tracks.get(current() ?? -1)
const playlist = () => library.playlists.find((p) => p.id === page.playlist)
function note(msg: string) {
  const box = modal.open ? $('#form-note') : $('#messages')
  box.textContent = msg
  clearTimeout(messageTimer)
  messageTimer = window.setTimeout(() => {
    box.textContent = ''
  }, 4700)
}
const reportError = (e: unknown) =>
  note(
    String(e)
      .replace(/^Error:\s*/, '')
      .slice(0, 400),
  )
const send = (action: Control) => api.control(action).catch(reportError)
function later(promise: Promise<unknown>) {
  void promise.catch(reportError)
}
function trackIds(items: Track[]) {
  return items.filter((t) => !t.missing).map((t) => t.id)
}
function activeNav() {
  for (const el of document.querySelectorAll<HTMLElement>('[data-page]'))
    el.setAttribute('aria-current', String(el.dataset.page === page.page))
  replaceContent($('#playlists'), render.playlistNav(library.playlists, tracks, page.playlist))
  $<HTMLButtonElement>('[data-do="back"]').disabled = back.length === 0
  $<HTMLButtonElement>('[data-do="forward"]').disabled = forward.length === 0
}
function open(where: Location, history = true) {
  if (history) {
    back.push(page)
    forward = []
  }
  page = where
  queryId++
  clearTimeout(searchTimer)
  search.value = ''
  filtered = null
  activeNav()
  draw(true)
}
function go(prev: boolean) {
  const from = prev ? back : forward,
    to = prev ? forward : back
  const dst = from.pop()
  if (dst) {
    to.push(page)
    open(dst, false)
  }
}
function applyTheme() {
  const l = prefs.theme === 'light' || (prefs.theme === 'system' && !scheme.matches)
  document.documentElement.dataset.theme = l ? 'light' : 'dark'
  const style = document.documentElement.style
  style.setProperty('--brand', prefs.accent)
  const channel = [1, 3, 5]
    .map((i) => parseInt(prefs.accent.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
  const y = channel[0] * 0.2126 + channel[1] * 0.7152 + channel[2] * 0.0722
  style.setProperty('--on-brand', y > 0.18 ? '#140e0c' : '#fff')
  style.setProperty(
    '--ink',
    l
      ? y > 0.17
        ? 'color-mix(in srgb,var(--brand) 48%,#260c08)'
        : prefs.accent
      : y < 0.28
        ? 'color-mix(in srgb,var(--brand) 55%,white)'
        : prefs.accent,
  )
  style.setProperty('zoom', String(prefs.scale / 100))
}
let saving = Promise.resolve()
function save(patch: Partial<Settings>) {
  Object.assign(prefs, patch)
  const snap = { ...prefs }
  saving = saving.then(() => api.savePreferences(snap)).catch(reportError)
}
async function askSearch(reset = true) {
  const id = ++queryId
  const term = search.value.trim()
  const result = term ? new Set(await api.search(term)) : null
  if (queryId !== id) return
  filtered = result
  draw(reset)
}
function requestSearch() {
  queryId++
  clearTimeout(searchTimer)
  searchTimer = window.setTimeout(() => later(askSearch()), 75)
}
async function load() {
  const token = ++libraryId
  const lib = await api.library()
  if (token !== libraryId) return
  library = lib
  credits = albumCredits(lib.tracks)
  tracks = new Map(lib.tracks.map((t) => [t.id, t]))
  if (page.page === 'playlist' && !playlist()) page = { page: 'albums' }
  activeNav()
  if (search.value.trim()) await askSearch(false)
  else draw(false)
  renderPlayer(true)
}
function draw(reset: boolean) {
  const old = reset ? 0 : work.scrollTop
  const key = page.page
  const searching = filtered !== null
  const groupMode = !searching && !['favorites', 'songs', 'playlist'].includes(key)
  groups = groupMode ? groupTracks(library.tracks, key, prefs.sort, credits) : []
  const group = page.key && groupMode ? groups.find((g) => g.key === page.key) : undefined
  if (!group && page.key && !searching) page = { page: key }
  const list = playlist()
  const browsing = groupMode && !group
  const title = searching ? 'Search results' : (group?.name ?? list?.name ?? render.pages[key])
  if (searching)
    rows = sorted(
      library.tracks.filter((t) => filtered!.has(t.id)),
      prefs.sort,
    )
  else if (group) rows = group.tracks
  else if (list) rows = list.items.map((id) => tracks.get(id)).filter((t): t is Track => !!t)
  else
    rows = sorted(
      key === 'favorites' ? library.tracks.filter((t) => t.favorite) : library.tracks,
      prefs.sort,
    )
  syncPlayButton()
  const n = browsing ? groups.length : rows.length
  const initial = !library.tracks.length && !list && !searching && key !== 'favorites'
  $('#add').hidden = initial
  $('#titlebar').innerHTML = initial
    ? ''
    : render.titleBar(
        title,
        group && key === 'albums' ? group.sub : '',
        n,
        (!list && !group) || searching,
        browsing,
        prefs,
        !!list && !searching,
        !browsing && rows.some((t) => !t.missing),
        !!group,
      )
  if (initial) {
    replaceContent(work, render.emptyLibrary())
    return
  }
  if (!n) {
    const msg = searching
      ? render.noItems(
          'No matches',
          'Search by title, filename, album, artist or genre.',
          button('clear-search', 'Clear search'),
        )
      : list
        ? render.noItems(
            'No songs yet',
            'Use a song’s menu to add it to this playlist.',
            button('all-songs', 'Browse songs'),
          )
        : render.noItems(
            'No favorites yet',
            'Use the heart beside a song to keep it here.',
            button('all-songs', 'Browse songs'),
          )
    replaceContent(work, msg)
    return
  }
  const cl = browsing ? 'library ' + prefs.layout : 'songs'
  replaceContent(work, `<div id="records" class="${cl}"></div>`)
  displayed = 0
  const previousBatch = reset ? 0 : old
  moreRows()
  while (displayed < n && work.scrollHeight < previousBatch + work.clientHeight + 100) moreRows()
  work.scrollTop = old
}
function fillViewport() {
  while ($('#records') && work.scrollHeight - work.clientHeight - work.scrollTop <= 100) {
    const old = displayed
    moreRows()
    if (displayed === old) break
  }
}
new ResizeObserver(fillViewport).observe(work)
function moreRows() {
  const root = $('#records')
  if (!root) return
  const browsing = root.classList.contains('library')
  const end = Math.min(displayed + 80, browsing ? groups.length : rows.length)
  if (end === displayed) return
  const parts: string[] = []
  for (let i = displayed; i < end; i++) {
    parts.push(
      browsing
        ? render.groupRow(groups[i], i, page.page, current())
        : render.trackRow(rows[i], i, current(), session.playing),
    )
  }
  const inserted = document.createElement('template')
  inserted.innerHTML = parts.join('')
  observeCovers(inserted.content)
  root.append(inserted.content)
  displayed = end
}
function start(items: Track[], idx: number = 0) {
  const chosen = items[idx]
  if (!chosen) return
  if (chosen.missing) {
    later(choose('locate', chosen.id))
    return
  }
  const ids = trackIds(items)
  void send({ type: 'replace', ids, index: ids.indexOf(chosen.id) })
}
function redrawState() {
  const shown = current()
  for (const el of work.querySelectorAll<HTMLElement>('.song')) {
    const active = Number(el.dataset.id) === shown
    el.classList.toggle('selected', active)
    const target = el.querySelector('.index')
    if (target)
      target.innerHTML =
        active && session.playing ? icon('wave', 16) : String(Number(el.dataset.index) + 1)
  }
  for (const record of work.querySelectorAll<HTMLElement>('.record-main')) {
    const songs = groups[Number(record.dataset.index)]?.tracks
    record.parentElement?.classList.toggle('selected', songs?.some((t) => t.id === shown) ?? false)
  }
}
function rangeFill(el: HTMLInputElement) {
  el.style.setProperty('--progress', (100 * Number(el.value)) / Math.max(1, Number(el.max)) + '%')
}
function position() {
  const length = session.duration_ms || track()?.duration_ms || 0
  const ms = seeking ? Number(seek.value) : session.position_ms
  if (!seeking) {
    seek.disabled = !length || !track()
    seek.max = String(length || 1)
    seek.value = String(Math.min(ms, length))
    rangeFill(seek)
  }
  $('#elapsed').textContent = duration(ms)
  $('#total').textContent = duration(length)
  seek.setAttribute('aria-valuetext', duration(ms) + ' of ' + duration(length))
  if (prefs.panel === 'lyrics' && loadedLyrics.length) highlightLyrics(ms)
}
function pressed(key: string, value: boolean) {
  $('[data-do="' + key + '"]').setAttribute('aria-pressed', String(value))
}
function changeIcon(name: string, g: string, title: string, n = 18, fill = false) {
  const target = $('[data-do="' + name + '"]')
  target.title = title
  target.setAttribute('aria-label', title)
  target.innerHTML = icon(g, n, fill)
}
function volumeUI() {
  const v = Math.round(session.volume * 100)
  if (!changingVolume) volume.value = String(v)
  rangeFill(volume)
  volume.title = v + '%'
  changeIcon('mute', v ? 'sound' : 'mute', v ? 'Mute' : 'Unmute', 19)
}
function syncPlayButton() {
  $<HTMLButtonElement>('[data-do="toggle"]').disabled = !track() && !rows.some((s) => !s.missing)
}
function renderPlayer(force = false) {
  const t = track()
  if (force) {
    replaceContent(
      $('#meta'),
      t
        ? `<button class="meta-main" data-do="now">${cover(t)}<span class="info"><span class="name">${esc(t.title)}</span><span class="artist">${esc(t.artist)}</span></span></button>${render.favorite(t)}`
        : `<div class="no-track">${icon('songs', 22)}No track selected</div>`,
    )
  }
  changeIcon(
    'toggle',
    session.loading ? 'clock' : session.playing ? 'pause' : 'play',
    session.loading ? 'Cancel loading' : session.playing ? 'Pause (Space)' : 'Play (Space)',
    20,
    !session.loading,
  )
  changeIcon(
    'repeat',
    session.queue.repeat === 'one' ? 'repeat1' : 'repeat',
    'Repeat ' + session.queue.repeat,
    18,
  )
  syncPlayButton()
  for (const n of ['next', 'previous']) {
    $<HTMLButtonElement>('[data-do="' + n + '"]').disabled = !t
  }
  pressed('repeat', session.queue.repeat !== 'off')
  pressed('shuffle', session.queue.shuffle)
  position()
  volumeUI()
  redrawState()
  if (force) drawPanel()
}
function drawPanel() {
  const t = track(),
    kind = prefs.panel
  const visible =
    (!compactLayout.matches || showOverlay) &&
    kind !== 'closed' &&
    !!(t || library.tracks.length) &&
    (kind !== 'now' || !!t)
  app.classList.toggle('with-panel', visible)
  panel.hidden = !visible
  for (const k of ['now', 'queue', 'lyrics'])
    $('.volume [data-do="' + k + '"]').setAttribute('aria-pressed', String(visible && kind === k))
  for (const k of ['now', 'queue', 'lyrics'])
    $<HTMLButtonElement>('.volume [data-do="' + k + '"]').disabled =
      (!t && k === 'now') || (!library.tracks.length && !t)
  const scroll = panel.querySelector('.queue.full')?.scrollTop ?? 0
  const active = document.activeElement as HTMLElement | null
  const restore = active && panel.contains(active) ? active.dataset : undefined
  if (visible && kind === 'lyrics' && t && lyricsFor === t.id && panel.querySelector('.lyrics')) {
    later(showLyrics(t, true))
    return
  }
  loadedLyrics = []
  lyricsFor = undefined
  lyricIndex = -1
  if (!visible) {
    replaceContent(panel, '')
    return
  }
  const q = session.queue
  const heading = (label: string, symbol: string, extra = '') =>
    `<div class="between"><h2 class="panel-title">${icon(symbol, 18)}${label}</h2><div class="row">${extra}${glyph('close-panel', 'Close panel', 'x', 18)}</div></div>`
  const item = (id: number, i: number, full: boolean) => {
    const found = tracks.get(id)
    return found ? render.playlistItem(found, i, full, session) : ''
  }
  let html = ''
  if (kind === 'queue') {
    html = heading('Queue', 'q', q.items.length ? button('clear-queue', 'Clear', '', 'text-btn') : '')
    html += `<div class="queue full">${q.items.length ? q.items.map((id, i) => item(id, i, true)).join('') : render.noItems('Queue is empty', 'Choose Play next or Add to queue from a song’s menu.')}</div>`
  } else if (kind === 'lyrics') {
    html = heading('Lyrics', 'text')
    html += t
      ? `<div class="lyric-song">${cover(t)}<div class="info"><div class="name">${esc(t.title)}</div><div class="artist">${esc(t.artist)}</div></div></div><div class="lyrics" tabindex="0">Looking for local lyrics…</div>`
      : render.noItems('Choose a song', 'Local lyrics appear here.')
  } else if (t) {
    const start = (q.index ?? -1) + 1
    const queue = q.items
      .slice(start, start + 8)
      .map((id, i) => item(id, start + i, false))
      .join('')
    html =
      cover(t, 'haze') +
      heading('Now playing', 'wave') +
      `<div class="now-body">${cover(t, 'big')}
     <div class="between now-meta"><div class="info"><div class="track" title="${esc(t.title)}">${esc(t.title)}</div><div class="artist">${esc(t.artist)} · ${esc(t.album)}</div></div>
     ${glyph('options', 'Track options', 'more', 20, `data-id="${t.id}"`)}</div>
     <div class="queue-head between"><h3>Up next</h3>${glyph('queue', 'View full queue', 'q')}</div>
     <div class="queue">${queue || '<p class="muted">End of the queue</p>'}</div></div>`
  }
  replaceContent(panel, html)
  if (kind === 'queue') {
    const list = $('.queue.full')
    if (scroll) list.scrollTop = scroll
    else list.querySelector('.selected')?.scrollIntoView({ block: 'nearest' })
  }
  if (kind === 'lyrics' && t) {
    lyricsFor = t.id
    later(showLyrics(t))
  }
  if (restore?.do) {
    const buttons = panel.querySelectorAll<HTMLButtonElement>('button[data-do]:enabled')
    Array.from(buttons)
      .find((b) => b.dataset.do === restore.do && b.dataset.index === restore.index)
      ?.focus({ preventScroll: true })
  }
}
async function showLyrics(t: Track, refresh = false) {
  const stamp = ++lyricQuery
  const host = $('.lyrics')
  let lines: Line[] = []
  try {
    lines = await api.lyrics(t.id)
  } catch (e) {
    reportError(e)
  }
  if (!host.isConnected || lyricsFor !== t.id || stamp !== lyricQuery) return
  if (
    refresh &&
    lines.length === loadedLyrics.length &&
    lines.every((line, i) => line.at_ms === loadedLyrics[i].at_ms && line.text === loadedLyrics[i].text)
  )
    return
  lyricIndex = -1
  loadedLyrics = lines
  manualLyricScroll = 0
  if (!lines.length) {
    host.innerHTML = `<h3>No lyrics found</h3><p>Use embedded lyrics or place <strong>${esc(
      pathParts(t.path)
        .pop()
        ?.replace(/\.[^.]+$/, '.lrc') ?? 'track.lrc',
    )}</strong> beside the audio file.</p>${button('retry-lyrics', 'Check again', 'refresh')}`
    return
  }
  host.innerHTML = lines
    .map((line, i) =>
      line.at_ms === null
        ? `<p>${esc(line.text)}</p>`
        : `<button class="line" data-do="line" data-index="${i}" title="Jump to ${duration(line.at_ms)}">${esc(line.text) || '♪'}</button>`,
    )
    .join('')
  host.onwheel = () => {
    manualLyricScroll = Date.now() + 6000
  }
  highlightLyrics(session.position_ms)
}
function highlightLyrics(ms: number) {
  const i = activeLine(loadedLyrics, ms)
  if (i === lyricIndex) return
  lyricIndex = i
  const host = $('.lyrics')
  if (!host) return
  host.querySelector('[aria-current]')?.removeAttribute('aria-current')
  const line = host.querySelector<HTMLElement>('[data-index="' + i + '"]')
  if (!line) return
  line.setAttribute('aria-current', 'true')
  if (Date.now() > manualLyricScroll)
    line.scrollIntoView({
      block: 'center',
      behavior: matchMedia('(prefers-reduced-motion:reduce)').matches ? 'instant' : 'smooth',
    })
}

function showModal(title: string, content: string) {
  if (modal.open) modal.close()
  modal.innerHTML = `<div class="modal-head between"><h2 id="modal-title">${esc(title)}</h2>${glyph('close', 'Close', 'x')}</div><div class="modal-body">${content}<span id="form-note" role="status"></span></div>`
  modal.showModal()
  modal.querySelector<HTMLElement>('input[type="text"],.menu-item')?.focus()
}
function showSettings() {
  showModal('Settings', render.settings(prefs, library, session.media_keys))
  rangeFill($('#scale'))
}
function listEditor(existing?: number, add?: number) {
  const original = library.playlists.find((p) => p.id === existing)
  const text = original ? 'Rename playlist' : 'New playlist'
  showModal(
    text,
    `<form id="playlist-form" data-list="${existing ?? 0}" data-track="${add ?? 0}">
   <label for="playlist-name">Playlist name</label><input id="playlist-name" type="text" maxlength="80" required autocomplete="off" value="${esc(original?.name || '')}">
   <div class="footer-actions">${button('close', 'Cancel')}<button class="action" type="submit">${original ? 'Save' : 'Create'}</button></div></form>`,
  )
}
function actionMenu(t: Track) {
  const list = playlist()
  const attr = `data-id="${t.id}"`
  showModal(
    t.title,
    [
      t.missing
        ? modalAction('locate', 'Locate a copy', 'folders', attr)
        : modalAction('play-next', 'Play next', 'playNext', attr) +
          modalAction('enqueue', 'Add to queue', 'q', attr),
      modalAction('pick-list', 'Add to playlist', 'plusBox', attr),
      list && !filtered ? modalAction('remove-member', 'Remove from playlist', 'x', attr) : '',
      modalAction('track-album', 'Go to album', 'album', attr),
      modalAction('track-artist', 'Go to artist', 'artists', attr),
      modalAction('details', 'Track information', 'info', attr),
      modalAction('forget', 'Remove from library', 'delete', attr),
    ].join(''),
  )
}
function playlistPicker(t: Track) {
  const a = `data-id="${t.id}"`
  showModal(
    'Add to playlist',
    modalAction('new-with', 'New playlist', 'plusBox', a) +
      library.playlists
        .map((list) => {
          const exists = list.items.includes(t.id)
          return modalAction(
            'add-member',
            list.name,
            exists ? 'check' : 'q',
            a + ` data-list="${list.id}" ${exists ? 'disabled' : ''}`,
            exists ? 'Already added' : quantity(list.items.length, 'song'),
          )
        })
        .join(''),
  )
}
function trackInfo(t: Track) {
  const info = [
    ['Artist', t.artist],
    ['Album', t.album],
    ['Album artist', t.album_artist],
    ['Genre', t.genre],
    ['Year', t.year],
    ['Track', t.track_no],
    ['Length', clock(t)],
    ['Type', t.path.split('.').pop()?.toUpperCase()],
    ['Available copies', t.copies],
    ['Plays', t.play_count],
    ['Location', t.path],
  ]
  showModal(
    t.title,
    `<dl>${info.map(([label, value]) => `<dt>${label}</dt><dd>${esc(value ?? '—')}</dd>`).join('')}</dl>` +
      button('locate', 'Locate an exact copy', 'folders', 'action', 'data-id="' + t.id + '"'),
  )
}
function showReport(r: Report) {
  const stat = [
    quantity(r.added, 'new track'),
    r.duplicates + ' duplicate copies',
    r.updated + ' updated',
    r.unchanged + ' unchanged',
    r.missing + ' unavailable',
    r.skipped + ' skipped',
  ]
  showModal(
    'Library scan',
    `<p>${stat.join(' · ')}</p><ul class="issues">${r.issues.map((i) => '<li>' + esc(i) + '</li>').join('')}</ul><p>Original files stay on disk. Identical copies share one library entry.</p>`,
  )
}
async function choose(kind: 'folder' | 'files' | 'locate', id?: number) {
  if (scanning) {
    note('A scan is already running.')
    return
  }
  modal.close()
  await api.choose(kind, id)
}
function playback() {
  if (!track()) start(rows.filter((t) => !t.missing))
  else void send({ type: 'toggle' })
}
async function doAction(b: HTMLButtonElement) {
  const { do: action, index, id, list } = b.dataset
  const t = tracks.get(Number(id)),
    i = Number(index)
  const key = b.dataset.groupKey
  const g = key === undefined ? groups[i] : groups.find((item) => item.key === key)
  const selected = playlist()
  if (modal.contains(b)) modal.close()
  if (key !== undefined && !g) {
    note('That group changed. Choose it again in the library.')
    return
  }
  switch (action) {
    case 'view':
      open({ page: b.dataset.page as Page })
      break
    case 'back':
      go(true)
      break
    case 'forward':
      go(false)
      break
    case 'up':
      open({ page: page.page })
      break
    case 'group':
      if (g) open({ page: page.page, key: g.key })
      break
    case 'group-actions':
      if (g) {
        const attr = `data-group-key="${esc(g.key)}"`
        showModal(
          g.name,
          modalAction('group', 'Open', 'album', attr) +
            modalAction('play-group', 'Play all', 'play', attr) +
            modalAction('queue-group', 'Add to queue', 'q', attr),
        )
      }
      break
    case 'play-group':
      if (g) start(g.tracks.filter((t) => !t.missing))
      break
    case 'queue-group':
      if (g) {
        const ids = trackIds(g.tracks)
        if (!ids.length) {
          note('No files in this group are available.')
          break
        }
        await api.control({ type: 'append', ids })
        note('Added available tracks to queue')
      }
      break
    case 'list':
    case 'grid':
      save({ layout: action })
      draw(true)
      break
    case 'clear-search':
      search.value = ''
      await askSearch()
      search.focus()
      break
    case 'settings':
      showSettings()
      break
    case 'show-license': {
      const license = $<HTMLTemplateElement>('#program-license').content.textContent
      showModal(
        'GNU AGPLv3',
        `<div class="license-content">${button('settings', 'Back to settings')}<pre tabindex="0" aria-label="License text"></pre></div>`,
      )
      const text = modal.querySelector<HTMLPreElement>('.license-content pre')!
      text.textContent = license
      text.focus({ preventScroll: true })
      break
    }
    case 'import':
      showModal(
        'Import music',
        modalAction(
          'folder',
          'Add a folder',
          'addfolder',
          '',
          'Include subfolders and watch for changes.',
        ) +
          modalAction(
            'files',
            'Choose audio files',
            'musicfile',
            '',
            'Add individual tracks to the library.',
          ) +
          modalAction(
            'rescan',
            'Rescan library',
            'refresh',
            '',
            'Check for new, moved or missing files.',
          ) +
          (latestReport ? modalAction('report', 'Last scan results', 'info') : '') +
          '<p class="hint">Original files stay in place. You can also drop local audio files and folders into this window.</p>',
      )
      break
    case 'report':
      if (latestReport) showReport(latestReport)
      break
    case 'folder':
    case 'files':
      await choose(action)
      break
    case 'locate':
      if (t) await choose('locate', t.id)
      break
    case 'rescan':
      if (!scanning) await api.rescan()
      break
    case 'play':
      start(rows, i)
      break
    case 'play-all':
      start(rows.filter((t) => !t.missing))
      break
    case 'all-songs':
      open({ page: 'songs' })
      break
    case 'toggle':
      playback()
      break
    case 'next':
    case 'previous':
    case 'shuffle':
    case 'repeat':
      await send({ type: action })
      break
    case 'favorite':
      if (t) {
        const on = !t.favorite
        await api.favorite(t.id, on)
        t.favorite = on
        if (page.page === 'favorites') draw(false)
        document
          .querySelectorAll<HTMLButtonElement>('button[data-do="favorite"][data-id="' + t.id + '"]')
          .forEach((btn) => {
            const label = on ? 'Remove from favorites' : 'Add to favorites'
            btn.setAttribute('aria-pressed', String(on))
            btn.setAttribute('aria-label', label)
            btn.title = label
            btn.innerHTML = icon('heart', 18, on)
          })
      }
      break
    case 'options':
      if (t) actionMenu(t)
      break
    case 'unwatch':
      if (b.dataset.root && library.roots.includes(b.dataset.root))
        showModal(
          'Stop watching this folder?',
          `<p class="path">${esc(b.dataset.root)}</p><p>Your songs and playlists stay here. New files in this folder will only appear if you import them or watch another folder that includes them.</p>
        <div class="footer-actions">${button('settings', 'Cancel')}${button('confirm-unwatch', 'Stop watching', '', 'action', `data-root="${esc(b.dataset.root)}"`)}</div>`,
        )
      break
    case 'confirm-unwatch':
      if (b.dataset.root) await api.stopWatching(b.dataset.root)
      break
    case 'forget':
      if (t)
        showModal(
          'Remove from library?',
          `<p>This removes “${esc(t.title)}” from your library, queue, favorites and playlists. Its play history will also be removed.</p>
      <p>All audio files stay on disk. To bring this song back, import it again.</p>
      <div class="footer-actions">${button('close', 'Cancel')}${button('confirm-forget', 'Remove', '', 'action', `data-id="${t.id}"`)}</div>`,
        )
      break
    case 'confirm-forget':
      if (t) await api.forget(t.id)
      break
    case 'details':
      if (t) trackInfo(t)
      break
    case 'track-album':
    case 'track-artist':
      if (t) {
        const p = action === 'track-album' ? 'albums' : 'artists'
        open({ page: p, key: keyFor(t, p, credits) })
      }
      break
    case 'enqueue':
    case 'play-next':
      if (t) {
        await api.control({ type: action === 'enqueue' ? 'append' : 'play_next', ids: [t.id] })
        note(action === 'enqueue' ? 'Added to queue' : 'Playing next')
      }
      break
    case 'pick-list':
      if (t) playlistPicker(t)
      break
    case 'new-with':
      if (t) listEditor(undefined, t.id)
      break
    case 'new-list':
      listEditor()
      break
    case 'add-member':
      if (t) {
        await api.membership(Number(list), t.id, true)
        await load()
        note('Added to playlist')
      }
      break
    case 'remove-member':
      if (t && selected) {
        await api.membership(selected.id, t.id, false)
        await load()
      }
      break
    case 'open-list':
      open({ page: 'playlist', playlist: Number(list) })
      break
    case 'playlist-options':
      if (selected)
        showModal(
          selected.name,
          modalAction('rename-list', 'Rename playlist', 'edit') +
            modalAction('delete-list', 'Delete playlist', 'delete'),
        )
      break
    case 'rename-list':
      if (selected) listEditor(selected.id)
      break
    case 'delete-list':
      if (selected)
        showModal(
          'Delete playlist?',
          `<p>Remove “${esc(selected.name)}” from BytePCM? Your audio files will stay on disk.</p><div class="footer-actions">${button('close', 'Cancel')}${button('confirm-delete', 'Delete playlist', '', 'action', 'data-list="' + selected.id + '"')}</div>`,
        )
      break
    case 'confirm-delete':
      await api.deletePlaylist(Number(list))
      open({ page: 'albums' }, false)
      back = back.filter((p) => p.playlist !== Number(list))
      forward = forward.filter((p) => p.playlist !== Number(list))
      await load()
      break
    case 'now':
    case 'lyrics':
    case 'queue':
    case 'close-panel':
      const closing =
        action === 'close-panel' || (!panel.hidden && prefs.panel === action && b.closest('.volume'))
      const returnTo = prefs.panel
      showOverlay = !closing
      save({ panel: closing ? 'closed' : action })
      drawPanel()
      if (closing && returnTo !== 'closed')
        $<HTMLButtonElement>('.volume [data-do="' + returnTo + '"]').focus({ preventScroll: true })
      fillViewport()
      break
    case 'jump':
      await send({ type: 'jump', index: i })
      break
    case 'move-up':
    case 'move-down':
      await send({ type: 'move', from: i, to: i + (action === 'move-up' ? -1 : 1) })
      break
    case 'remove':
      await send({ type: 'remove', index: i })
      break
    case 'clear-queue':
      showModal(
        'Clear queue?',
        `<p>Playback will stop. Your library and playlists stay intact.</p><div class="footer-actions">${button('close', 'Cancel')}${button('confirm-clear', 'Clear queue', '', 'action')} </div>`,
      )
      break
    case 'confirm-clear':
      await send({ type: 'clear' })
      break
    case 'mute':
      if (session.volume > 0) previousVolume = session.volume
      await send({ type: 'volume', level: session.volume === 0 ? previousVolume : 0 })
      break
    case 'line': {
      const ms = loadedLyrics[i]?.at_ms
      if (ms !== null && ms !== undefined) {
        manualLyricScroll = 0
        await send({ type: 'seek', ms })
      }
      break
    }
    case 'retry-lyrics':
      drawPanel()
      break
  }
}

modal.addEventListener('submit', (e) => {
  e.preventDefault()
  const form = e.target as HTMLFormElement
  if (form.id !== 'playlist-form') return
  later(
    (async () => {
      const value = $<HTMLInputElement>('#playlist-name').value.trim()
      if (!value) {
        note('Give the playlist a name.')
        return
      }
      const id = await api.playlist(value, Number(form.dataset.list) || undefined)
      const add = Number(form.dataset.track)
      if (add) await api.membership(id, add, true)
      modal.close()
      await load()
      if (add) note('Playlist created and song added')
      else open({ page: 'playlist', playlist: id }, !form.dataset.list || form.dataset.list === '0')
    })(),
  )
})
compactLayout.addEventListener('change', () => {
  showOverlay = false
  drawPanel()
})
document.addEventListener('pointerdown', (event) => {
  if (
    showOverlay &&
    compactLayout.matches &&
    !(event.target as Element).closest('#playing,.player,dialog')
  ) {
    showOverlay = false
    drawPanel()
  }
})
document.addEventListener('click', (event) => {
  const el = event.target as Element
  const b = el.closest<HTMLButtonElement>('button[data-do]')
  if (b) {
    event.preventDefault()
    if (b.dataset.do === 'accent') {
      save({ accent: b.dataset.hex! })
      applyTheme()
      $<HTMLInputElement>('#custom').value = prefs.accent
      modal
        .querySelectorAll('[data-hex]')
        .forEach((el) => el.setAttribute('aria-pressed', String(el === b)))
      return
    }
    later(doAction(b))
  }
  if (el === modal) {
    const r = modal.getBoundingClientRect()
    if (
      event.clientX < r.left ||
      event.clientX > r.right ||
      event.clientY < r.top ||
      event.clientY > r.bottom
    )
      modal.close()
  }
})
document.addEventListener('contextmenu', (e) => {
  const row = (e.target as Element).closest<HTMLElement>('.song')
  if (row) {
    const t = tracks.get(Number(row.dataset.id))
    if (t) {
      e.preventDefault()
      actionMenu(t)
    }
  }
})
document.addEventListener('change', (event) => {
  const el = event.target as HTMLInputElement
  if (el.id === 'sort') {
    save({ sort: el.value as Settings['sort'] })
    draw(true)
  }
  if (el.id === 'theme') {
    save({ theme: el.value as Settings['theme'] })
    applyTheme()
  }
  if (el.id === 'custom') {
    save({ accent: el.value })
    applyTheme()
    modal
      .querySelectorAll('[data-hex]')
      .forEach((a) => a.setAttribute('aria-pressed', String(a.getAttribute('data-hex') === el.value)))
  }
  if (el.id === 'scale') {
    save({ scale: Number(el.value) })
    applyTheme()
  }
})
document.addEventListener('input', (event) => {
  const el = event.target as HTMLInputElement
  if (el.id === 'scale') {
    $('#percent').textContent = el.value + '%'
    rangeFill(el)
  }
})
work.addEventListener(
  'scroll',
  () => {
    if (work.scrollHeight - work.clientHeight - work.scrollTop < 280) moreRows()
  },
  { passive: true },
)
search.addEventListener('input', requestSearch)
seek.oninput = () => {
  seeking = true
  position()
  rangeFill(seek)
}
seek.onchange = () => {
  seeking = false
  session.position_ms = Number(seek.value)
  void send({ type: 'seek', ms: session.position_ms })
}
seek.onpointercancel = () => {
  seeking = false
  position()
}
volume.oninput = () => {
  changingVolume = true
  rangeFill(volume)
  const now = Date.now()
  if (now - savedAt > 70) {
    void send({ type: 'volume', level: Number(volume.value) / 100 })
    savedAt = now
  }
}
volume.onchange = () => {
  changingVolume = false
  void send({ type: 'volume', level: Number(volume.value) / 100 })
}
volume.onpointercancel = () => {
  changingVolume = false
  volumeUI()
}
scheme.addEventListener('change', applyTheme)
function showShortcuts(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || modal.open) return
  const el = event.target as HTMLElement
  const k = event.key.toLowerCase()
  const ctrl = event.ctrlKey || event.metaKey
  let result = true
  if (ctrl && k === 'k') {
    search.focus()
    search.select()
  } else if (ctrl && k === 'o') {
    later(choose(event.shiftKey ? 'folder' : 'files'))
  } else if (ctrl && k === ',') {
    showSettings()
  } else if (k === 'escape' && search.value) {
    search.value = ''
    void askSearch()
    work.focus()
  } else if (el === seek && !ctrl && !event.altKey && (k === 'arrowleft' || k === 'arrowright')) {
    void send({ type: 'adjust', delta: k === 'arrowleft' ? -5000 : 5000 })
  } else if (el.matches('input,select,textarea,[contenteditable]')) return
  else if (event.altKey && (k === 'arrowleft' || k === 'arrowright')) go(k === 'arrowleft')
  else if (ctrl && (k === 'arrowleft' || k === 'arrowright'))
    void send({ type: k === 'arrowleft' ? 'previous' : 'next' })
  else if (event.altKey || ctrl) return
  else if (k === ' ' && !el.closest('button')) {
    if (!event.repeat) playback()
  } else if (track() && (k === 'arrowleft' || k === 'arrowright'))
    void send({ type: 'adjust', delta: k === 'arrowleft' ? -5000 : 5000 })
  else if ((k === 'arrowup' || k === 'arrowdown') && el.closest('#work,.queue,.lyrics,.sidebar')) return
  else if (k === 'arrowup' || k === 'arrowdown')
    void send({
      type: 'volume',
      level: Math.min(1, Math.max(0, session.volume + (k === 'arrowup' ? 0.05 : -0.05))),
    })
  else if (k === 'q' || k === 'l')
    $<HTMLButtonElement>('.volume [data-do="' + (k === 'q' ? 'queue' : 'lyrics') + '"]').click()
  else if (k === 'escape' && !panel.hidden) $<HTMLButtonElement>('[data-do="close-panel"]').click()
  else result = false
  if (result) event.preventDefault()
}
document.addEventListener('keydown', showShortcuts)
function progress(label: string) {
  $('#index').textContent = label
  $('#add').toggleAttribute('disabled', scanning)
}
async function boot() {
  const attach = [
    listen<number>('volume-level', (value) => {
      session.volume = value
      volumeUI()
    }),
    listen<Session>('session', (s) => {
      const changed =
        current() !== s.queue.items[s.queue.index ?? -1] ||
        session.queue.index !== s.queue.index ||
        session.queue.items.length !== s.queue.items.length ||
        session.queue.items.some((t, i) => s.queue.items[i] !== t)
      session = s
      renderPlayer(changed)
    }),
    listen<{ id: number; position_ms: number }>('position', (event) => {
      if (event.id === current()) {
        session.position_ms = event.position_ms
        position()
      }
    }),
    listen<number>('started', (id) => {
      const t = tracks.get(id)
      if (t) t.play_count++
    }),
    listen<string>('player-error', note),
    listen('library-changed', () => later(load())),
    listen('index-begin', () => {
      scanning = true
      progress('Scanning…')
    }),
    listen<{ scanned: number; added: number }>('index-progress', (p) =>
      progress('Scanned ' + p.scanned.toLocaleString()),
    ),
    listen<string>('index-failed', (e) => {
      scanning = false
      progress('')
      note(e)
    }),
    listen<{ report: Report; message?: string | null; automatic: boolean; unmonitored: number }>(
      'index-done',
      (v) => {
        const r = v.report
        scanning = false
        progress('')
        if (v.message) {
          later(load())
          note(v.message)
          return
        }
        if (!v.automatic || r.added || r.skipped || r.duplicates) latestReport = r
        later(load())
        if (v.unmonitored)
          note('A music folder is unavailable for watching. Use Rescan when it reconnects.')
        else if (!v.automatic || r.added)
          note(
            [
              r.added ? quantity(r.added, 'song') + ' added' : 'Library checked',
              r.duplicates ? r.duplicates + ' duplicates grouped' : '',
              r.skipped ? r.skipped + ' skipped · See last scan' : '',
              r.missing ? r.missing + ' unavailable' : '',
            ]
              .filter(Boolean)
              .join(' · '),
          )
      },
    ),
    listen('tauri://drag-enter', () => {
      $('.drop-hint').hidden = false
    }),
    listen('tauri://drag-over', () => {
      $('.drop-hint').hidden = false
    }),
    listen('tauri://drag-drop', () => {
      $('.drop-hint').hidden = true
    }),
    listen('tauri://drag-leave', () => {
      $('.drop-hint').hidden = true
    }),
  ]
  await Promise.all(attach)
  ;[session, prefs] = await Promise.all([api.session(), api.preferences()])
  applyTheme()
  await load()
  if (library.tracks.length || library.roots.length) await api.rescan()
}
boot().catch((e) => {
  reportError(e)
  work.innerHTML = render.noItems(
    'Could not open this library',
    'Close and reopen BytePCM. Your source files are untouched.',
  )
})
