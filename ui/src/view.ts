import { cover } from './art.js'
import { icon, logo } from './icons.js'
import {
  duration,
  esc,
  quantity,
  sortNames,
  type Page,
  type Group,
  type Library,
  type Track,
  type Settings,
  type Playlist,
  type Session,
} from './model.js'

export const pages = {
  albums: 'Albums',
  songs: 'Songs',
  artists: 'Artists',
  genres: 'Genres',
  folders: 'Folders',
  favorites: 'Favorites',
  playlist: 'Playlist',
}
const symbols: Record<string, string> = {
  albums: 'album',
  songs: 'songs',
  artists: 'artists',
  genres: 'genres',
  folders: 'folders',
  favorites: 'heart',
}
export const glyph = (act: string, txt: string, g: string, n = 18, attrs = '', fill = false) =>
  `<button class="tool" data-do="${act}" title="${esc(txt)}" aria-label="${esc(txt)}" ${attrs}>${icon(g, n, fill)}</button>`
export const button = (act: string, txt: string, g = '', style = 'secondary', attrs = '') =>
  `<button type="button" data-do="${act}" class="${style}" ${attrs}>${g ? icon(g, 17) : ''}<span>${esc(txt)}</span></button>`
export function favorite(t: Track) {
  return glyph(
    'favorite',
    t.favorite ? 'Remove from favorites' : 'Add to favorites',
    'heart',
    18,
    `data-id="${t.id}" aria-pressed="${t.favorite}"`,
    t.favorite,
  )
}
export function shell() {
  return `<aside id="sidebar">
  <div class="brand">${logo}<span>BytePCM</span></div>
  <nav aria-label="Library"><h2 class="subheading">Library</h2>
    ${Object.keys(symbols)
      .map((p) =>
        button(
          'view',
          pages[p as Page],
          symbols[p],
          'nav',
          `data-page="${p}" title="${pages[p as Page]}"`,
        ),
      )
      .join('')}
  </nav>
  <div class="divider"></div>
  <div class="playlist-title between"><h2 class="subheading">Playlists</h2>${glyph('new-list', 'Create playlist', 'plus')}</div>
  <div class="playlists" id="playlists"></div>
  <div id="left-bottom">${button('settings', 'Settings', 'settings', 'nav', 'title="Settings (Ctrl+,)"')}</div>
 </aside>
 <section class="center-pane">
   <header class="top between">
    <div class="history">${glyph('back', 'Go back (Alt+Left)', 'left', 19)}${glyph('forward', 'Go forward (Alt+Right)', 'right', 19)}</div>
    <label class="search">${icon('search', 18)}
      <input type="search" maxlength="200" autocomplete="off" id="search" placeholder="Search your library" aria-label="Search all music" aria-keyshortcuts="Control+k"><kbd>Ctrl K</kbd>
    </label>
    <span id="index" role="status"></span>
    ${button('import', 'Import music', 'plus', 'action', 'id="add"')}
   </header>
   <div id="titlebar"></div>
   <div class="work" id="work" tabindex="0" aria-label="Music library"></div>
 </section>
 <aside id="playing" aria-label="Playback panel"></aside>
 <footer class="player" aria-label="Playback controls">
  <div class="meta" id="meta"></div>
  <div class="transport">
   <div class="ctrl">
    ${glyph('shuffle', 'Shuffle', 'shuffle', 18)}${glyph('previous', 'Previous track (Ctrl+Left)', 'bolt', 19, '', true)}
    ${glyph('toggle', 'Play (Space)', 'play', 20, '', true)}
    ${glyph('next', 'Next track (Ctrl+Right)', 'next', 19, '', true)}${glyph('repeat', 'Repeat off', 'repeat', 19)}
   </div>
   <div class="bar"><time id="elapsed">0:00</time><input type="range" min="0" max="1" value="0" id="seek" step="100" aria-label="Seek"><time id="total">0:00</time></div>
  </div>
  <div class="volume">${glyph('mute', 'Mute', 'sound', 19)}<input type="range" id="volume" min="0" max="100" step="1" value="65" aria-label="Volume">
    <span class="vbar"></span>${glyph('lyrics', 'Lyrics (L)', 'text', 18)}${glyph('queue', 'Queue (Q)', 'q', 18)}${glyph('now', 'Now playing', 'panel', 18)}
  </div>
 </footer>
 <div class="drop-hint" hidden>${icon('addfolder', 52)}Drop audio files or folders here</div>`
}
export function playlistNav(lists: Playlist[], map: Map<number, Track>, current?: number): string {
  return (
    lists
      .map(
        (p) =>
          `<button class="nav playlist" data-do="open-list" data-list="${p.id}" aria-current="${p.id === current}" title="${esc(p.name)}">${p.items.length ? cover(map.get(p.items[0])) : icon('q', 18)}<span>${esc(p.name)}</span></button>`,
      )
      .join('') || '<button class="nav first" data-do="new-list">New playlist</button>'
  )
}
export function titleBar(
  title: string,
  subtitle: string,
  count: number,
  showSort: boolean,
  showGrid: boolean,
  settings: Settings,
  editing: boolean,
  playable: boolean,
  back: boolean,
): string {
  const options = Object.entries(sortNames)
    .map(([k, v]) => `<option value="${k}" ${settings.sort === k ? 'selected' : ''}>${v}</option>`)
    .join('')
  return `<div class="heading between">
   <div class="heading-left">${back ? glyph('up', 'Back to collection', 'back', 21) : ''}
     <div class="info"><h1 title="${esc(title)}">${esc(title)}</h1>${subtitle ? `<p>${esc(subtitle)}</p>` : ''}</div>
     <span class="count" aria-label="${count} items">${count.toLocaleString()}</span>
   </div>
   <div class="buttons">
     ${playable ? button('play-all', 'Play all', 'play', 'secondary play-all') : ''}
     ${showSort ? `<label class="sort"><select id="sort" title="Sort this view" aria-label="Sort this view">${options}</select>${icon('chev', 14)}</label>` : ''}
     ${showGrid ? `<div class="viewmode" role="group" aria-label="Layout">${glyph('grid', 'Grid', 'grid', 16, 'aria-pressed="' + (settings.layout === 'grid') + '"')}${glyph('list', 'List', 'list', 17, 'aria-pressed="' + (settings.layout === 'list') + '"')}</div>` : ''}
     ${editing ? glyph('playlist-options', 'Playlist options', 'more', 20) : ''}
   </div>
 </div>`
}
export function emptyLibrary() {
  return `<div class="empty-start">
  <div class="collection-art" aria-hidden="true">
    <div class="glow"></div><div class="disc"></div>
    <div class="sleeve"><i></i><b></b><span>${logo}</span></div>
  </div>
  <h1>Your music goes here</h1>
  <p>Choose a folder or drop audio files into this window.<br>Your music stays right where it is.</p>
  <div class="intro-actions">${button('folder', 'Add folder', 'addfolder', 'action')}${button('files', 'Choose files', 'musicfile')}</div>
  <div class="codecs">MP3 &nbsp;·&nbsp; FLAC &nbsp;·&nbsp; WAV &nbsp;·&nbsp; AAC &nbsp;·&nbsp; M4A &nbsp;·&nbsp; OGG</div>
 </div>`
}
export function noItems(title: string, detail: string, extra = '') {
  return `<div class="empty"><div class="symbol">${icon('songs', 36)}</div><h2>${esc(title)}</h2><p>${esc(detail)}</p>${extra}</div>`
}
export function groupRow(g: Group, i: number, page: Page, current?: number): string {
  const playing = g.tracks.some((t) => t.id === current)
  const sub = g.sub + (page === 'albums' && g.cover.year ? ' · ' + g.cover.year : '')
  return `<article class="record ${playing ? 'selected' : ''}">
   <button class="record-main" data-do="group" data-index="${i}" title="${esc(g.name)} · ${quantity(g.tracks.length, 'song')}">
     ${cover(g.cover, page === 'artists' ? 'portrait' : '')}
     <span class="info"><span class="name">${esc(g.name)}</span><span class="artist" title="${esc(sub)}">${esc(sub)}</span></span>
   </button>
   ${glyph('group-actions', 'More for ' + g.name, 'more', 17, `data-index="${i}"`)}
 </article>`
}
export function trackRow(t: Track, i: number, current?: number, playing = false): string {
  const a = `data-id="${t.id}" data-index="${i}"`
  return `<article class="song ${current === t.id ? 'selected' : ''} ${t.missing ? 'missing' : ''}" ${a}>
  <button data-do="${t.missing ? 'locate' : 'play'}" class="song-main" ${a} title="${esc((t.missing ? 'Locate ' : 'Play ') + t.title)}">
    <span class="index">${current === t.id && playing ? icon('wave', 16) : i + 1}</span>
    ${cover(t)}<span class="info"><span class="name">${esc(t.title)}</span><span class="artist">${esc(t.artist)}</span></span>
    <span class="album">${esc(t.album)}</span>
  </button>
  <span class="song-clock">${t.missing ? 'Locate' : duration(t.duration_ms)}</span>
  ${favorite(t)}${glyph('options', 'More for ' + t.title, 'more', 18, a)}
 </article>`
}

export function playlistItem(t: Track, i: number, full: boolean, s: Session): string {
  const selected = i === s.queue.index,
    last = i === s.queue.items.length - 1
  return `<div class="item ${selected ? 'selected' : ''}">
  <button class="item-main" data-do="jump" data-index="${i}" title="Play ${esc(t.title)}">
   ${cover(t)}<span class="info"><span class="name">${esc(t.title)}</span><span class="artist">${esc(t.artist)}</span></span>
   ${full ? '' : `<span class="time">${duration(t.duration_ms)}</span>`}
  </button>
  ${full ? `<div class="small-actions">${glyph('move-up', 'Move up', 'up2', 15, `data-index="${i}" ${i === 0 ? 'disabled' : ''}`)}${glyph('move-down', 'Move down', 'down', 15, `data-index="${i}" ${last ? 'disabled' : ''}`)}${glyph('remove', 'Remove from queue', 'x', 14, `data-index="${i}"`)}</div>` : ''}
 </div>`
}
export function modalAction(action: string, label: string, ic: string, attr = '', hint = '') {
  return `<button class="menu-item" data-do="${action}" ${attr}>${icon(ic, 19)}<span class="info"><span>${esc(label)}</span>${hint ? '<small>' + esc(hint) + '</small>' : ''}</span></button>`
}
export function settings(p: Settings, library: Library, keys: boolean) {
  const themes = ['dark', 'light', 'system']
  const swatches = [
    ['Apricot', '#ff895f'],
    ['Lagoon', '#5dddc7'],
    ['Lilac', '#bdabff'],
    ['Rose', '#ff92af'],
    ['Sky', '#76baff'],
  ]
  return `<div class="settings">
  <h3>Appearance</h3>
  <div class="setting"><label for="theme">Theme</label><select id="theme">${themes.map((t) => `<option value="${t}" ${t === p.theme ? 'selected' : ''}>${t[0].toUpperCase() + t.slice(1)}</option>`).join('')}</select></div>
  <div class="setting"><span>Accent</span><div class="swatches">${swatches.map(([name, color]) => `<button data-do="accent" title="${name}" aria-label="${name}" aria-pressed="${p.accent === color}" data-hex="${color}" class="swatch" style="background:${color}"></button>`).join('')}<input type="color" id="custom" value="${esc(p.accent)}" title="Custom accent" aria-label="Custom accent"></div></div>
  <div class="setting"><label for="scale">Interface size</label><span class="row"><input id="scale" type="range" min="85" max="125" step="5" value="${p.scale}"><output id="percent">${p.scale}%</output></span></div>
  <h3>Library</h3><p>${quantity(library.tracks.length, 'recording')} · ${quantity(library.roots.length, 'watched folder')}</p>
  <ul class="roots">${library.roots.map((t) => `<li><span>${esc(t)}</span>${button('unwatch', 'Stop watching', '', 'text-btn', `data-root="${esc(t)}" aria-label="Stop watching ${esc(t)}"`)}</li>`).join('')}</ul>
  <div class="row">${button('folder', 'Add folder', 'addfolder')}${button('rescan', 'Rescan', 'refresh')}</div>
  <h3>Keyboard</h3>
  <div class="keymap">${[
    ['Play or pause', 'Space'],
    ['Seek 5 seconds', '←   →'],
    ['Previous or next', 'Ctrl  ←   →'],
    ['Adjust volume', '↑   ↓'],
    ['Find music', 'Ctrl  K'],
    ['Add files', 'Ctrl  O'],
    ['Add folder', 'Ctrl  Shift  O'],
    ['Queue / Lyrics', 'Q   L'],
    ['Settings', 'Ctrl  ,'],
  ]
    .map((v) => `<span>${v[0]}</span><kbd>${v[1]}</kbd>`)
    .join('')}</div>
  <h3>BytePCM 0.1.0</h3><p>Personal Catalog of Music · AGPLv3 only<br>${keys ? 'OS media controls connected' : 'OS media controls unavailable'}<br>Music and preferences are stored locally.</p>
  <p>© 2026 BytePCM contributors. This program comes without warranty. You may modify and redistribute it under the GNU Affero General Public License, version 3 only.</p>
  ${button('show-license', 'Read the license', 'info')}
 </div>`
}
