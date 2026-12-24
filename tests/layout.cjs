'use strict'
const { chromium } = require('playwright-core'),
  path = require('node:path'),
  fs = require('node:fs'),
  assert = require('node:assert/strict')
const root = process.cwd(),
  local = path.join(root, '.local', 'screens')
fs.mkdirSync(local, { recursive: true })
// Serve only in-memory, intercepted test routes. This script is never bundled.
const site = 'http://bytepcm.localhost'
;(async () => {
  const context = await chromium.launchPersistentContext('', {
    executablePath:
      process.env.BYTEPCM_EDGE || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    headless: true,
    viewport: { width: 1360, height: 842 },
    deviceScaleFactor: 1,
    colorScheme: 'dark',
    args: [
      '--disable-background-networking',
      '--disable-component-update',
      '--disable-sync',
      '--host-resolver-rules=MAP * ~NOTFOUND',
    ],
  })
  try {
    const page = context.pages()[0],
      errors = []
    page.setDefaultTimeout(4500)
    page.on('pageerror', (e) => errors.push(e.message))
    await context.route('**/*', async (route) => {
      const req = route.request(),
        url = new URL(req.url())
      if (url.origin !== site) {
        errors.push('unexpected request ' + url.origin)
        return route.abort()
      }
      const name = url.pathname.replace(/^\/+/, '') || 'index.html'
      if (name === 'favicon.ico') return route.fulfill({ status: 204 })
      if (!/^[a-z]+\.(html|css|js)$/.test(name)) return route.abort()
      return route.fulfill({ path: path.join(root, 'ui', 'dist', name) })
    })
    const art = fs.readFileSync(path.join(root, 'design', 'cover-studies.png')).toString('base64')
    await page.addInitScript(
      ({ art }) => {
        const names = [
          ['Solar Drift', 'Nara Vale', 'Afterglow'],
          ['Soft Focus', 'Ellis North', 'Folded Light'],
          ['Higher Ground', 'Faint Atlas', 'Pale Horizon'],
          ['Forms in Blue', 'Milo James', 'Sidewalk'],
          ['Green Room', 'Cedar Lane', 'Passenger'],
          ['In Bloom', 'June Arlow', 'Velvet Air'],
          ['Static Coast', 'Villamar', 'Parasol'],
          ['Liquid State', 'Oryn', 'Silverline'],
          ['Quiet Hours', 'Laura Sol', 'Last Warm Day'],
        ]
        const list = [4, 1, 2, 3, 6, 5, 8, 7, 0].map((n, i) => ({
          id: n + 1,
          title: names[n][2],
          artist: names[n][1],
          album: names[n][0],
          album_artist: names[n][1],
          path: 'C:\\Example\\' + names[n][0] + '\\' + names[n][2] + '.flac',
          missing: false,
          copies: 1,
          genre: 'Indie',
          year: 2025 - i,
          track_no: 1,
          disc_no: 1,
          artwork: String(n),
          favorite: n === 0,
          added: 100 - i,
          play_count: 1,
          duration_ms: 258000 - i * 6000,
        }))
        if (location.search.includes('guests')) {
          const [first, other] = list
          const album = Array.from({ length: 12 }, (_, i) => {
            const artist = ['North', 'North/Guest', 'North/Guest/Third'][i % 3]
            return {
              ...first,
              id: i + 1,
              added: 200 + i,
              title: `Song ${i + 1}`,
              artist,
              album_artist: artist,
              year: 2024,
              track_no: i + 1,
              path: `/disc-${i % 2}/${i}.flac`,
            }
          })
          list.splice(0, list.length, ...album, { ...other, id: 13 })
        }
        const img = new Image()
        img.src = 'data:image/png;base64,' + art
        const fill = location.search.includes('data')
        const session = {
          queue: {
            index: fill ? 0 : null,
            items: fill ? [1, 5, 2, 8, 3, 4, 6, 7, 9] : [],
            shuffle: false,
            repeat: 'off',
          },
          volume: 0.67,
          duration_ms: fill ? 258000 : 0,
          position_ms: fill ? 92000 : 0,
          playing: false,
          media_keys: true,
        }
        const library = {
          tracks: fill ? list : [],
          playlists: fill
            ? [
                [9, 'Night drive'],
                [7, 'Slow mornings'],
                [8, 'Deep focus'],
              ].map(([id, name]) => ({ id, name, items: [id] }))
            : [],
          roots: [],
        }
        const prefs = {
          theme: location.search.includes('light') ? 'light' : 'dark',
          accent: '#ff895f',
          panel: 'now',
          layout: 'grid',
          scale: location.search.includes('large') ? 125 : 100,
          sort: 'recent',
        }
        window.__TAURI__ = {
          event: { listen: async () => () => {} },
          core: {
            invoke: async (k, v) => {
              if (k === 'cover') {
                await img.decode()
                const id = Number(v.key),
                  cv = document.createElement('canvas')
                cv.width = cv.height = 410
                cv.getContext('2d').drawImage(
                  img,
                  (id % 3) * 418 + 2,
                  Math.floor(id / 3) * 418 + 2,
                  414,
                  414,
                  0,
                  0,
                  410,
                  410,
                )
                return cv.toDataURL('image/jpeg', 0.96)
              }
              if (k === 'preferences') return prefs
              if (k === 'session') return session
              if (k === 'library') return library
              if (k === 'search')
                return list
                  .filter((t) =>
                    [t.title, t.artist].some((value) =>
                      value.toLowerCase().includes(v.query.toLowerCase()),
                    ),
                  )
                  .map((t) => t.id)
              if (k === 'save_preferences' || k === 'rescan') return
              throw Error('unexpected ' + k)
            },
          },
        }
      },
      { art },
    )
    async function check(width, height, mode, capture) {
      await page.setViewportSize({ width, height })
      await page.goto(site + '/?' + mode)
      const full = mode.includes('data')
      await page.waitForSelector(full ? '.record .cover img' : '.empty-start')
      if (full)
        await page.waitForFunction(() => document.querySelectorAll('.record .cover img').length >= 2)
      await page.waitForFunction(() =>
        Array.from(document.images).every((i) => i.complete && i.naturalWidth > 0),
      )
      await page.waitForTimeout(250)
      const detail = await page.evaluate(() => {
        const app = document.querySelector('#app').getBoundingClientRect(),
          footer = document.querySelector('.player').getBoundingClientRect()
        const out = []
        for (const s of [
          '.center-pane',
          '#sidebar',
          '.player',
          '.top',
          '.bar',
          '.queue',
          '.meta',
          '.volume',
          '.transport',
          '.heading',
          '.work',
        ]) {
          const e = document.querySelector(s)
          if (!e || !e.clientWidth) continue
          if (e.scrollWidth > e.clientWidth + 3) out.push([s, e.scrollWidth, e.clientWidth])
        }
        return {
          w: innerWidth,
          h: innerHeight,
          app: [app.width, app.height],
          bottom: footer.bottom,
          out,
          assets: document.images.length,
          controls: document.querySelectorAll('button:not(:disabled)').length,
        }
      })
      assert.equal(detail.out.length, 0, JSON.stringify(detail.out))
      assert.ok(Math.abs(detail.bottom - height) <= 1)
      assert.ok(Math.abs(detail.app[0] - width) <= 1)
      const scrollKey = await page.evaluate(() => {
        const e = document.querySelector('#work')
        e.focus()
        const event = new KeyboardEvent('keydown', {
          key: 'ArrowDown',
          bubbles: true,
          cancelable: true,
        })
        return e.dispatchEvent(event)
      })
      assert.ok(scrollKey, 'List scrolling was intercepted by volume controls')
      if (!full) {
        const c = await page.evaluate(() => {
          const h = document.querySelector('.empty-start h1').getBoundingClientRect()
          const icon = document.querySelector('.sleeve').getBoundingClientRect()
          const button = document.querySelector('.intro-actions').getBoundingClientRect()
          return {
            iconBottom: icon.bottom,
            heading: h.top,
            buttons: button.bottom,
            player: document.querySelector('.player').getBoundingClientRect().top,
          }
        })
        assert.ok(c.iconBottom <= c.heading && c.buttons <= c.player, JSON.stringify(c))
      }
      console.log(mode, JSON.stringify(detail))
      if (capture) await page.screenshot({ path: path.join(local, capture + '.png') })
      if (full) {
        await page.locator('[data-page=songs]').click()
        assert.equal(await page.locator('.song').count(), 9)
        await page.locator('.volume [data-do=queue]').click()
        assert.equal(await page.locator('.queue.full .item').count(), 9)
        await page.keyboard.press('Escape')
        assert.equal(await page.evaluate(() => document.activeElement.dataset.do), 'queue')
        await page.locator('#search').fill('silverline')
        await page.waitForFunction(() => document.querySelectorAll('.song').length === 1)
        await page.keyboard.press('Escape')
        await page.locator('[data-do=settings]').click()
        await page.waitForSelector('dialog[open]')
        await page.waitForTimeout(250)
        if (width === 1360 && !mode.includes('light'))
          await page.screenshot({ path: path.join(local, 'prefs.png') })
        assert.match(await page.locator('.settings').innerText(), /AGPLv3 only/)
        await page.locator('[data-do=show-license]').click()
        const legal = page.locator('.license-content pre')
        assert.equal(
          await legal.textContent(),
          fs.readFileSync(path.join(root, 'LICENSE'), 'utf8').replaceAll('\r\n', '\n'),
        )
        assert.ok(
          await legal.evaluate(
            (e) => e.scrollWidth <= e.clientWidth + 2 && document.activeElement === e,
          ),
        )
        await page.locator('.license-content [data-do=settings]').click()
        await page.waitForSelector('#theme')
        await page.keyboard.press('Escape')
      }
    }
    await check(1360, 842, '', 'welcome')
    await check(1360, 842, 'data', 'albums')
    await check(1360, 842, 'data-light', 'light-view')
    await check(790, 535, 'data', 'compact')
    await check(790, 535, 'data-large', 'large-view')
    await check(1040, 700, 'data', 'middle')
    await check(1920, 1080, 'data', 'desktopwide')
    await check(820, 565, 'large', 'welcome-small')
    await check(790, 535, 'large', 'smallest-empty')
    await check(1000, 710, 'light', 'first-light')
    await check(1100, 700, 'data-large', 'mid-large')
    // The newest song supplies the cover, but the lead credit belongs on the card.
    await page.setViewportSize({ width: 1040, height: 700 })
    await page.goto(site + '/?data-guests')
    await page.waitForSelector('.record-main')
    const cards = page.locator('.record-main')
    assert.equal(await cards.count(), 2)
    assert.equal(await cards.first().locator('.artist').textContent(), 'North · 2024')
    const checkAlbum = async () => {
      assert.equal(await page.locator('#titlebar .heading-left p').textContent(), 'North')
      assert.deepEqual(
        await page.locator('.song .name').allTextContents(),
        Array.from({ length: 12 }, (_, i) => 'Song ' + (i + 1)),
      )
      assert.equal(await page.locator('.song .artist').nth(2).textContent(), 'North/Guest/Third')
    }
    await cards.first().click()
    await checkAlbum()
    await page.locator('[data-page=songs]').click()
    await page.locator('.song[data-id="3"] [data-do="options"]').click()
    await page.locator('dialog [data-do="track-album"]').click()
    await checkAlbum()
    console.log('Album grouping, original song credits and track-to-album navigation passed.')
    await page.locator('[data-page=artists]').click()
    assert.deepEqual(await cards.locator('.name').allTextContents(), ['North', 'Ellis North'])
    assert.deepEqual(await cards.locator('.artist').allTextContents(), ['12 songs', '1 song'])
    const expectedArtistSongs = Array.from({ length: 12 }, (_, i) => [
      i + 1,
      'Song ' + (i + 1),
      ['North', 'North/Guest', 'North/Guest/Third'][i % 3],
    ])
    const checkArtist = async () => {
      assert.equal(await page.locator('#titlebar h1').textContent(), 'North')
      assert.deepEqual(
        await page
          .locator('.song')
          .evaluateAll((els) =>
            els
              .map((e) => [
                Number(e.dataset.id),
                e.querySelector('.name').textContent,
                e.querySelector('.artist').textContent,
              ])
              .sort((a, b) => a[0] - b[0]),
          ),
        expectedArtistSongs,
      )
    }
    await cards.first().click()
    await checkArtist()
    await page.locator('[data-page=songs]').click()
    await page.locator('.song[data-id="3"] [data-do="options"]').click()
    await page.locator('dialog [data-do="track-artist"]').click()
    await checkArtist()
    await page.locator('#search').fill('Third')
    await page.waitForFunction(() => document.querySelectorAll('.song').length === 4)
    assert.deepEqual(
      await page.locator('.song .artist').allTextContents(),
      Array(4).fill('North/Guest/Third'),
    )
    await page.locator('.song [data-do="options"]').first().click()
    await page.locator('dialog [data-do="track-artist"]').click()
    await checkArtist()
    assert.equal(await page.locator('#search').inputValue(), '')
    console.log('Artist grouping, original song credits and track-to-artist navigation passed.')
    assert.deepEqual(errors, [])
  } finally {
    await context.close()
  }
})().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
