import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const readText = (rel) => readFileSync(join(root, rel), 'utf8')
const readJson = (rel) => JSON.parse(readText(rel))

function tomlSection(toml, name) {
  const lines = toml.split(/\r?\n/)
  const header = `[${name}]`
  const start = lines.findIndex((line) => line.trim() === header)
  assert.notEqual(start, -1, `Cargo.toml must contain [${name}]`)
  const body = []
  for (let i = start + 1; i < lines.length; i++) {
    const trimmed = lines[i].trim()
    if (/^\[/.test(trimmed)) break
    body.push(trimmed)
  }
  return body
}

function tomlString(lines, key) {
  const pattern = new RegExp(`^${key}\\s*=\\s*(["'])([^"']+)\\1(?:\\s*(?:#.*)?)?$`)
  for (const line of lines) {
    const match = line.match(pattern)
    if (match) return match[2]
  }
  return undefined
}

function settingsFunctionSource(source) {
  const start = source.indexOf('export function settings(')
  assert.notEqual(start, -1, 'ui/src/view.ts must export settings()')
  const rest = source.slice(start + 1)
  const nextExport = rest.search(/\r?\nexport\s/)
  const block = nextExport === -1 ? source.slice(start) : source.slice(start, start + 1 + nextExport)
  return block.replace(/\/\*[\s\S]*?\*\/|^\s*\/\/.*$/gm, '')
}

test('root LICENSE is GNU Affero General Public License v3 with network-source provision', () => {
  const license = readText('LICENSE').replace(/\s+/g, ' ').trim()
  assert.match(license, /^GNU AFFERO GENERAL PUBLIC LICENSE\b/i)
  assert.match(license, /\bVersion 3,\s*19 November 2007\b/i)
  assert.match(license, /\b13\.\s*Remote Network Interaction\b/i)
  assert.match(license, /interacting with it remotely through a computer network/i)
  assert.match(license, /opportunity to receive the Corresponding Source/i)
})

test('root package manifests declare AGPL-3.0-only', () => {
  const workspacePackage = tomlSection(readText('Cargo.toml'), 'workspace.package')
  const pkg = readJson('package.json')
  const lock = readJson('package-lock.json')

  assert.equal(tomlString(workspacePackage, 'license'), 'AGPL-3.0-only')
  assert.equal(pkg.license, 'AGPL-3.0-only')
  assert.equal(lock.packages?.['']?.license, 'AGPL-3.0-only')
})

test('UI Settings view displays AGPLv3 license', () => {
  const settings = settingsFunctionSource(readText('ui/src/view.ts'))
  assert.match(settings, />[^<]*\bAGPLv3\b/)
})

test('version is consistent across Cargo.toml, package.json, package-lock.json, and tauri.conf.json', () => {
  const workspacePackage = tomlSection(readText('Cargo.toml'), 'workspace.package')
  const cargoVersion = tomlString(workspacePackage, 'version')
  const pkg = readJson('package.json')
  const lock = readJson('package-lock.json')
  const tauri = readJson('src-tauri/tauri.conf.json')

  assert.ok(cargoVersion, 'Cargo.toml [workspace.package] must declare a version')
  assert.ok(
    settingsFunctionSource(readText('ui/src/view.ts')).includes('BytePCM ' + cargoVersion + '</h3>'),
  )
  assert.equal(pkg.version, cargoVersion)
  assert.equal(lock.version, cargoVersion)
  assert.equal(lock.packages?.['']?.version, cargoVersion)
  assert.equal(tauri.version, cargoVersion)
})
