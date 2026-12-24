import test from 'node:test'
import assert from 'node:assert/strict'
import {
  activeLine,
  albumCredits,
  duration,
  esc,
  groupTracks,
  keyFor,
  parentFolder,
  sorted,
  colorSeed,
} from '../ui/dist/model.js'

const song = (id, overrides = {}) => ({
  id,
  title: 'Song ' + id,
  track_no: id,
  disc_no: 1,
  artist: 'A',
  album_artist: 'A',
  album: 'Record',
  genre: 'Jazz',
  added: 10,
  play_count: 0,
  artwork: null,
  path: 'C:\\Audio\\Set\\Studio' + id + '.mp3',
  ...overrides,
})

test('tag text is always plain text, including attribute delimiters', () => {
  assert.equal(
    esc('<img src="x" onerror=\'x\'>&'),
    '&lt;img src=&quot;x&quot; onerror=&#39;x&#39;&gt;&amp;',
  )
})
test('albums are keyed by both title and album artist with a safe separator', () => {
  assert.notEqual(
    keyFor(song(1, { album: 'A|B', album_artist: 'C' }), 'albums'),
    keyFor(song(2, { album: 'B', album_artist: 'C|A' }), 'albums'),
  )
  assert.equal(groupTracks([song(2), song(1, { album_artist: 'B' })], 'albums', 'name').length, 2)
})
test('compilation sort honors disc and track numbers and finds art after the first song', () => {
  const input = [
    song(2),
    song(1, { artist: 'Guest', artwork: 'cover' }),
    song(3, { disc_no: 2, track_no: 1 }),
  ]
  const [album] = groupTracks(input, 'albums', 'recent')
  assert.deepEqual(
    album.tracks.map((t) => t.id),
    [1, 2, 3],
  )
  assert.equal(album.cover.artwork, 'cover')
  assert.equal(album.sub, 'A')
  assert.deepEqual(
    input.map((t) => t.id),
    [2, 1, 3],
  )
})
const credited = (id, artist, extras = {}) =>
  song(id, { artist, album_artist: artist, year: 2024, artwork: 'cover', ...extras })

test('album browsing and song navigation use the same credit in every sort order', () => {
  const input = [
    credited(2, 'North/Guest/Third', { path: '/one/second.mp3', added: 70 }),
    credited(1, 'North', { path: '/two/first.mp3' }),
    credited(3, 'North feat. Dawn'),
    credited(4, 'North; Alba'),
  ]
  const original = structuredClone(input)
  const credits = albumCredits(input)
  for (const sort of ['recent', 'name', 'artist', 'year', 'plays']) {
    const albums = groupTracks(input, 'albums', sort)
    assert.equal(albums.length, 1)
    assert.equal(albums[0].sub, 'North')
    assert.deepEqual(
      albums[0].tracks.map((t) => t.id),
      [1, 2, 3, 4],
    )
    for (const t of input) assert.equal(keyFor(t, 'albums', credits), albums[0].key)
    const artists = groupTracks(input, 'artists', sort, credits)
    assert.equal(artists.length, 1)
    assert.equal(artists[0].name, 'North')
    assert.equal(artists[0].sub, '4 songs')
    assert.deepEqual(artists[0].tracks, sorted(input, sort))
    for (const t of input) assert.equal(keyFor(t, 'artists', credits), artists[0].key)
  }
  assert.deepEqual(input, original)
})

test('artist tiles use the first credit even on singles without album evidence', () => {
  const input = [
    'North / Guest / Third',
    'North; Guest',
    'North feat. Guest',
    'North (ft. Guest)',
    'North featuring Guest',
    'Guest/North',
  ].map((artist, i) => credited(i + 1, artist, { artwork: null, track_no: null }))
  const artists = groupTracks(input, 'artists', 'name')
  assert.deepEqual(
    artists.map((g) => [g.name, g.tracks.length]),
    [
      ['Guest', 1],
      ['North', 5],
    ],
  )
  assert.deepEqual(artists.flatMap((g) => g.tracks.map((t) => t.id)).sort(), [1, 2, 3, 4, 5, 6])
  assert.equal(input[0].artist, 'North / Guest / Third')
  assert.equal(keyFor(input[0], 'albums'), keyFor(credited(1, 'North / Guest / Third'), 'albums'))
})

test('keep band names, ambiguous punctuation and distinct compilation artists intact', () => {
  for (const name of ['PX/QZ', 'City & Sky', 'Strings, Inc.', 'North/', 'North//East', '/East']) {
    assert.equal(keyFor(credited(1, name), 'artists'), name)
  }
  const compilation = [
    credited(1, 'North/Guest', { album_artist: 'Various Artists' }),
    credited(2, 'West', { album_artist: 'Various Artists' }),
  ]
  assert.deepEqual(
    groupTracks(compilation, 'artists', 'name').map((g) => g.name),
    ['North', 'West'],
  )
  assert.equal(groupTracks(compilation, 'albums', 'name').length, 1)
  assert.equal(
    keyFor(credited(1, 'Day/Night/Guest', { album_artist: 'Day/Night' }), 'artists'),
    'Day/Night',
  )
})

test('a shared album artist confirms a slash name for both solo and guest tracks', () => {
  for (const suffix of ['/Guest', ' (ft. Guest)', ' [feat. Guest]', '; Guest', ' featuring Guest']) {
    const songs = [
      credited(1, 'Day/Night'),
      credited(2, 'Day/Night' + suffix, { album_artist: 'Day/Night' }),
    ]
    const credits = albumCredits(songs)
    for (const page of ['albums', 'artists']) {
      const groups = groupTracks(songs, page, 'recent', credits)
      assert.equal(groups.length, 1)
      assert.equal(groups[0].tracks.length, 2)
      for (const t of songs) assert.equal(keyFor(t, page, credits), groups[0].key)
    }
    assert.equal(keyFor(songs[0], 'artists', credits), 'Day/Night')
    // The same band can have an untagged guest credit on a different release.
    const single = credited(3, 'Day/Night/Third', { album: 'Single', artwork: null })
    assert.equal(keyFor(single, 'artists', albumCredits([...songs, single])), 'Day/Night')
  }
})

test('ambiguous releases keep the original album credits', () => {
  const lead = credited(1, 'North')
  for (const extra of [
    { artwork: null },
    { artwork: 'another' },
    { year: 2021 },
    { album: 'Elsewhere' },
    { track_no: 1 },
    { track_no: null },
    { album_artist: 'North/Other' },
  ]) {
    assert.equal(groupTracks([lead, credited(2, 'North/Guest', extra)], 'albums', 'recent').length, 2)
  }
  for (const artist of ['Northeast/Guest', 'Northbound', 'North/', 'Other']) {
    assert.equal(groupTracks([lead, credited(2, artist)], 'albums', 'recent').length, 2)
  }
  for (const extra of [{ album: 'Unknown album' }, { artwork: null }]) {
    const tracks = [credited(1, 'North', extra), credited(2, 'North/Guest', extra)]
    assert.equal(groupTracks(tracks, 'albums', 'recent').length, 2)
  }
})

test('incomplete tags cannot split tracks with the same existing album credit', () => {
  const group = [
    credited(1, 'North'),
    credited(2, 'North/Guest'),
    credited(3, 'North', { artwork: null }),
    credited(4, 'South', { artwork: 'other', track_no: 1 }),
    credited(5, 'South/Guest', { artwork: 'other', track_no: 2 }),
  ]
  const albums = groupTracks(group, 'albums', 'name')
  const original = albums.find((album) => album.tracks.some((t) => t.id === 1))
  assert.ok(original.tracks.some((t) => t.id === 3))
  const unrelated = albums.find((album) => album.sub === 'South')
  assert.deepEqual(
    unrelated.tracks.map((t) => t.id),
    [4, 5],
  )
})

test('two missing years do not identify a release', () => {
  const input = [credited(1, 'North', { year: null }), credited(2, 'North/Guest', { year: null })]
  assert.equal(groupTracks(input, 'albums', 'name').length, 2)
})

test('inferred editions keep their own track lists when year or cover differs', () => {
  for (const edition of [{ year: 2025 }, { artwork: 'new-cover' }]) {
    const input = [
      credited(1, 'North'),
      credited(2, 'North/Guest'),
      credited(3, 'North', { track_no: 1, ...edition }),
      credited(4, 'North/Other', { track_no: 2, ...edition }),
    ]
    const groups = groupTracks(input, 'albums', 'recent')
    assert.deepEqual(
      groups.map((g) => g.tracks.map((t) => t.id)),
      [
        [3, 4],
        [1, 2],
      ],
    )
    const credits = albumCredits(input)
    for (const group of groups) {
      for (const t of group.tracks) assert.equal(keyFor(t, 'albums', credits), group.key)
    }
  }
})

test('a slash in a band name is preserved and disc numbers disambiguate track positions', () => {
  const pair = [credited(1, 'Day/Night'), credited(2, 'Day/Night/Sun', { disc_no: 2, track_no: 1 })]
  const [album] = groupTracks(pair, 'albums', 'recent')
  assert.equal(album.sub, 'Day/Night')
  const artists = groupTracks(pair, 'artists', 'name')
  assert.deepEqual(
    artists.map((g) => g.name),
    ['Day/Night'],
  )
  assert.equal(keyFor(pair[1], 'artists', albumCredits(pair)), artists[0].key)
  assert.equal(album.tracks.length, 2)
  const unanchored = [credited(1, 'Day/Sun'), credited(2, 'Day/Moon')]
  assert.equal(groupTracks(unanchored, 'albums', 'recent').length, 2)
})

test('folders with identical names have distinct identities across roots', () => {
  const input = [song(1, { path: 'D:\\Field\\Set\\One.mp3' }), song(2)]
  assert.equal(groupTracks(input, 'folders', 'recent').length, 2)
  assert.equal(parentFolder('/Volumes/Field/One.flac'), '/Volumes/Field')
  assert.equal(parentFolder('C:\\My Albums\\One.wav'), 'C:\\My Albums')
})
test('missing album tags use folders, untagged artists sort consistently', () => {
  const input = [
    song(1, { album: 'Unknown album' }),
    song(2, { album: 'Unknown album', path: '/other/file.wav' }),
  ]
  assert.equal(groupTracks(input, 'albums', 'recent').length, 2)
  assert.equal(groupTracks(input, 'artists', 'recent').length, 1)
})
test('lyrics highlight seeks both directions and handle simultaneous timestamps', () => {
  const lines = [0, 100, 250, 250, 400].map((at_ms) => ({ at_ms, text: 'test' }))
  assert.equal(activeLine(lines, -10), -1)
  assert.equal(activeLine(lines, 250), 3)
  assert.equal(activeLine(lines, 900), 4)
  assert.equal(activeLine(lines, 130), 1)
  assert.equal(activeLine([{ at_ms: null, text: 'A line' }], 1000), -1)
  assert.equal(activeLine([], 0), -1)
})
test('numeric sorting and hour-long recordings', () => {
  assert.deepEqual(
    sorted([song(10), song(3)], 'name').map((t) => t.id),
    [3, 10],
  )
  assert.equal(duration(125000), '2:05')
  assert.equal(duration(3603000), '1:00:03')
  assert.equal(duration(-3), '0:00')
  assert.equal(colorSeed('Tone'), colorSeed('Tone'))
})
