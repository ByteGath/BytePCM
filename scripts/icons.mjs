// Generate the project's waveform mark at each Windows icon size without a graphics toolchain.
import { deflateSync, crc32 } from 'node:zlib'
import { mkdir, writeFile } from 'node:fs/promises'
const root = new URL('../src-tauri/icons/', import.meta.url)
await mkdir(root, { recursive: true })
const int = (n) => {
  const b = Buffer.alloc(4)
  b.writeUInt32BE(n)
  return b
}
function block(type, bytes = Buffer.alloc(0)) {
  const data = Buffer.concat([Buffer.from(type), bytes])
  return Buffer.concat([int(bytes.length), data, int(crc32(data))])
}
function pixel(x, y) {
  const u = Math.max(Math.abs(x - 16) - 9, 0),
    v = Math.max(Math.abs(y - 16) - 9, 0)
  if (u * u + v * v > 49) return [0, 0, 0, 0]
  const bg = [
    29 + Math.round((24 * (32 - y)) / 32),
    24 + Math.round((9 * (32 - y)) / 32),
    29 + Math.round((6 * (32 - y)) / 32),
    255,
  ]
  const widths = [2, 6, 10, 6, 3]
  for (let i = 0; i < 5; i++) {
    const dx = x - 6 - i * 5,
      dy = Math.max(0, Math.abs(y - (i === 4 ? 14 : 16)) - widths[i])
    if (dx * dx + dy * dy <= 3.35) return [255, 113 + i * 12, 76 + i * 10, 255]
  }
  return (x - 26) ** 2 + (y - 22.5) ** 2 < 3.8 ? [255, 246, 229, 255] : bg
}
function png(n) {
  const data = Buffer.alloc((n * 4 + 1) * n)
  for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++) {
      const acc = [0, 0, 0, 0]
      for (let i = 0; i < 4; i++)
        for (let j = 0; j < 4; j++) {
          const value = pixel(((x + (i + 0.5) / 4) * 32) / n, ((y + (j + 0.5) / 4) * 32) / n)
          for (let c = 0; c < 4; c++) acc[c] += value[c]
        }
      const pos = y * (4 * n + 1) + x * 4 + 1
      for (let c = 0; c < 4; c++) data[pos + c] = Math.round(acc[c] / 16)
    }
  const hdr = Buffer.concat([int(n), int(n), Buffer.from([8, 6, 0, 0, 0])])
  return Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    block('IHDR', hdr),
    block('IDAT', deflateSync(data)),
    block('IEND'),
  ])
}
const sizes = [16, 24, 32, 48, 64, 128, 256],
  images = sizes.map(png)
const header = Buffer.alloc(6 + sizes.length * 16)
header.writeUInt16LE(1, 2)
header.writeUInt16LE(sizes.length, 4)
let off = header.length
for (const [i, n] of sizes.entries()) {
  const p = 6 + i * 16
  header[p] = header[p + 1] = n % 256
  header.writeUInt16LE(1, p + 4)
  header.writeUInt16LE(32, p + 6)
  header.writeUInt32LE(images[i].length, p + 8)
  header.writeUInt32LE(off, p + 12)
  off += images[i].length
}
await writeFile(new URL('icon.ico', root), Buffer.concat([header, ...images]))
await writeFile(new URL('icon.png', root), images.at(-1))
