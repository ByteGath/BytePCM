// Executed only by the opt-in Rust desktop test, with generated local audio.
window.addEventListener('DOMContentLoaded', async () => {
  const api = window.__TAURI__.core
  const invoke = (cmd, args) => api.invoke(cmd, args)
  const mark = (phase) => invoke('exercise', { phase })
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
  const get = (s) => document.querySelector(s)
  const click = (s) => {
    const el = get(s)
    if (!el) throw Error('Missing control ' + s)
    el.click()
  }
  const by = (act) => '[data-do="' + act + '"]'
  const action = (act) => click(by(act))
  const ctl = (type, extra = {}) => invoke('control', { action: { type, ...extra } })
  const wait = async (condition, msg, limit = 4000) => {
    const until = Date.now() + limit
    do {
      if (await condition()) return
      await sleep(55)
    } while (Date.now() < until)
    throw Error(msg + ' · ' + get('#messages')?.textContent?.slice(0, 160))
  }
  try {
    await mark('started')
    await wait(() => get('.empty-start') || get('#records'), 'UI startup')
    let l = await invoke('library')
    const initiallyEmpty = !l.tracks.length
    const thumbnail = () => mark('thumbnail-status')
    const testTaskbar = (await thumbnail()) !== 'off'
    if (testTaskbar) {
      const expected = initiallyEmpty ? 'empty' : 'paused'
      await wait(async () => (await thumbnail()) === expected, 'Explorer thumbnail ' + expected, 8000)
    }
    if (initiallyEmpty) {
      await mark('import')
      await wait(
        async () => (await invoke('library')).tracks.length === 6 && get('.record'),
        'imported audio',
        12000,
      )
      click('[data-page="folders"]')
      await wait(() => document.querySelectorAll('.record').length === 2, 'folder list')
      action('group-actions')
      const before = get('#modal-title').textContent
      await mark('incoming')
      await wait(async () => (await invoke('library')).tracks.length === 7, 'watch folder import', 8000)
      await wait(() => document.querySelectorAll('.record').length === 3, 'new group received')
      click('#modal ' + by('group'))
      if (get('#titlebar h1').textContent !== before) throw Error('Open changed selection after rescan')
      await mark('active menu kept correct folder')
      const added = (await invoke('library')).tracks.find((x) => x.path.endsWith('Study.aac'))
      await mark('rename')
      const changed = async (name) =>
        (await invoke('library')).tracks.find((x) => x.id === added.id)?.path.endsWith(name)
      await wait(() => changed('River.aac'), 'watch rename', 7000)
      if (!(await invoke('search', { query: 'River.aac' })).includes(added.id))
        throw Error('rename not indexed')
      await mark('restore')
      await wait(() => changed('Study.aac'), 'watch restore', 7000)
      await mark('watcher verified')
      l = await invoke('library')
    }
    const track = l.tracks.find((x) => x.path.endsWith('Study.mp3'))
    if (!track || !track.artwork || track.duration_ms < 3500) throw Error('metadata missing')
    const sample = track.id
    const status = () => invoke('session')
    await mark(
      'catalog size ' + l.tracks.length + '; media keys attached ' + (await status()).media_keys,
    )
    if (!initiallyEmpty) {
      if (
        !l.tracks.some((t) => t.favorite) ||
        !l.playlists.some((p) => p.name === 'Test list' && p.items.includes(sample))
      )
        throw Error('library did not persist')
      if (
        (await status()).queue.items.length !== 2 ||
        (await status()).playing ||
        (await status()).volume !== 0 ||
        (await invoke('preferences')).theme !== 'light'
      )
        throw Error('session recovery mismatch')
      await mark('persistence verified')
    }
    await ctl('volume', { level: 0 })
    await wait(async () => (await status()).volume === 0, 'volume')
    const search = get('#search')
    if (initiallyEmpty) {
      search.value = 'nonexistent_260'
      search.dispatchEvent(new Event('input', { bubbles: true }))
      await wait(() => get('#work').textContent.includes('No matches'), 'no search matches')
      if (!get(by('toggle')).disabled) throw Error('play enabled for no results')
      click('[data-page="songs"]')
      if (get(by('toggle')).disabled) throw Error('play disabled with songs')
    }
    search.value = 'measure 1'
    search.dispatchEvent(new Event('input', { bubbles: true }))
    await wait(
      () =>
        get('.song') &&
        document.querySelectorAll('.song').length === 1 &&
        get('.song .name').textContent === 'Measure 1',
      'search',
    )
    await wait(() => get('.song .cover img')?.naturalWidth > 0, 'cover render')
    if (initiallyEmpty) {
      click('.song ' + by('favorite'))
      await wait(
        async () => (await invoke('library')).tracks.find((t) => t.id === sample)?.favorite,
        'favorite',
      )
      action('options')
      action('pick-list')
      action('new-with')
      get('#playlist-name').value = 'Test list'
      get('#playlist-form').requestSubmit()
      await wait(() => get('.playlist') && get('.playlist').textContent === 'Test list', 'playlist')
    }
    search.value = ''
    search.dispatchEvent(new Event('input', { bubbles: true }))
    await sleep(180)
    for (const p of ['artists', 'genres', 'folders', 'favorites', 'albums', 'songs']) {
      click('[data-page="' + p + '"]')
      await wait(() => get('#records')?.children.length > 0, p + ' browse')
    }
    const next = l.tracks.find((t) => t.id !== sample && t.path.endsWith('Study.flac'))
    const chosen = [sample, next.id]
    await ctl('replace', { ids: chosen, index: 0 })
    await ctl('stop')
    await sleep(450)
    if ((await status()).playing || (await status()).loading) throw Error('stale playback after Stop')
    if (testTaskbar) {
      const atTrack = async (index, playing) => {
        const s = await status()
        return (
          s.queue.index === index &&
          !s.loading &&
          s.playing === playing &&
          (await thumbnail()) === (playing ? 'playing' : 'paused')
        )
      }
      await wait(() => atTrack(0, false), 'thumbnail ready')
      await mark('thumbnail-toggle')
      await wait(() => atTrack(0, true), 'thumbnail play')
      await mark('thumbnail-toggle')
      await wait(() => atTrack(0, false), 'thumbnail pause')
      await mark('thumbnail-next')
      await wait(() => atTrack(1, true), 'thumbnail next')
      await ctl('seek', { ms: 0 })
      await mark('thumbnail-previous')
      await wait(() => atTrack(0, true), 'thumbnail previous')
      await ctl('stop')
      await wait(() => atTrack(0, false), 'thumbnail after stop')
      await mark('Explorer thumbnail controls verified')
    }
    await ctl('play')
    await wait(
      async () => (await status()).playing && get('#meta .name')?.textContent === 'Measure 1',
      'play',
    )
    if (!get('.lyrics')) click('.volume ' + by('lyrics'))
    await wait(() => get('.lyrics')?.textContent.includes('silver'), 'embedded lyrics')
    await wait(async () => (await status()).position_ms > 75, 'playing')
    action('toggle')
    await wait(async () => !(await status()).playing, 'pause')
    await ctl('seek', { ms: 1200 })
    await wait(async () => (await status()).position_ms >= 1000, 'seek')
    action('next')
    await wait(
      async () =>
        (await status()).queue.index === 1 &&
        (await status()).playing &&
        get('#meta .name')?.textContent === next.title,
      'next',
    )
    await ctl('pause')
    await wait(
      () => get('.lyrics [data-index="1"]')?.textContent === 'Copper sky',
      'synchronized sidecar',
    )
    click('.lyrics [data-index="1"]')
    await wait(
      async () =>
        (await status()).position_ms >= 1490 &&
        get('.lyrics [aria-current="true"]')?.textContent === 'Copper sky',
      'jump from lyric',
    )
    await mark('timed lyrics and seek verified')
    click('.volume ' + by('queue'))
    await wait(() => document.querySelectorAll('.queue.full .item').length === 2, 'queue')
    click('.queue.full ' + by('move-down'))
    await wait(async () => (await status()).queue.index === 0, 'reorder')
    action('shuffle')
    action('repeat')
    await wait(async () => (await status()).queue.repeat !== 'off', 'repeat')
    action('settings')
    get('#theme').value = 'light'
    get('#theme').dispatchEvent(new Event('change', { bubbles: true }))
    await wait(async () => (await invoke('preferences')).theme === 'light', 'theme')
    action('close')
    await mark('search, art, favorites, playlist, browse, transport, lyrics, queue, theme passed')
    if (!initiallyEmpty) {
      const oldSize = l.tracks.length
      click('[data-page="songs"]')
      const target = '.song[data-id="' + sample + '"] ' + by('options')
      click(target)
      action('forget')
      click('#modal ' + by('close'))
      if ((await invoke('library')).tracks.length !== oldSize) throw Error('cancel changed library')
      click(target)
      action('forget')
      action('confirm-forget')
      await wait(
        async () =>
          (await invoke('library')).tracks.length === oldSize - 1 &&
          !(await status()).queue.items.includes(sample) &&
          !get('.song[data-id="' + sample + '"]'),
        'remove from catalog and queue',
      )
      await invoke('rescan')
      await wait(() => get('#messages').textContent.includes('Library checked'), 'rescan after removal')
      if ((await invoke('library')).tracks.some((t) => t.path === track.path))
        throw Error('removed track restored by watcher')
      action('settings')
      action('unwatch')
      action('confirm-unwatch')
      await wait(async () => (await invoke('library')).roots.length === 0, 'unwatch')
      if ((await invoke('library')).tracks.length !== oldSize - 1)
        throw Error('unwatch removed extra songs')
      await mark('removed only requested catalog references and stopped watching')
    }
    await mark('finish')
  } catch (e) {
    await mark('fail ' + String(e).slice(0, 390))
  }
})
