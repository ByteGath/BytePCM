// Optional local test fixtures. Generates tones, never reads personal music.
import { mkdir, stat } from 'node:fs/promises'
import { resolve, join } from 'node:path'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
const root = fileURLToPath(new URL('../', import.meta.url))
const folder = resolve(root, '.local', 'samples', 'formats')
await mkdir(folder, { recursive: true })
const formats = [
  ['mp3', 'libmp3lame'],
  ['flac', 'flac'],
  ['wav', 'pcm_s16le'],
  ['m4a', 'aac'],
  ['aac', 'aac'],
  ['ogg', 'libvorbis'],
  ['alac.m4a', 'alac'],
]
for (const [n, [ext, codec]] of formats.entries()) {
  const dest = join(folder, 'Study.' + ext)
  if (await stat(dest).catch(() => null)) continue
  const argv = [
    '-nostdin',
    '-n',
    '-loglevel',
    'error',
    '-f',
    'lavfi',
    '-i',
    'sine=frequency=' + (280 + n * 37) + ':duration=4:sample_rate=44100',
  ]
  if ([0, 1, 3].includes(n))
    argv.push(
      '-i',
      join(root, 'src-tauri', 'icons', 'icon.png'),
      '-map',
      '0:a',
      '-map',
      '1:v',
      '-c:v',
      'copy',
      '-disposition:v',
      'attached_pic',
    )
  for (const [k, v] of Object.entries({
    artist: 'BytePCM Lab',
    album: 'Short Studies',
    title: 'Measure ' + (n + 1),
    genre: 'Instrumental',
    track: n + 1 + '/7',
    date: '2026',
  }))
    argv.push('-metadata', k + '=' + v)
  argv.push('-c:a', codec)
  if (n === 0) argv.push('-metadata', 'lyrics=A road of silver over the sand.', '-id3v2_version', '3')
  execFileSync('ffmpeg', [...argv, dest], { windowsHide: true, stdio: 'inherit' })
}
console.log('Generated test fixtures in ' + folder)
