import test from 'node:test'
import assert from 'node:assert/strict'
import {
  activeLine,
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
