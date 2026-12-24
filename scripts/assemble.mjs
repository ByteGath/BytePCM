import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises'
const dest = new URL('../ui/dist/', import.meta.url)
await mkdir(dest, { recursive: true })
await copyFile(new URL('../ui/app.css', import.meta.url), new URL('app.css', dest))

// Include the same legal text as the release packages. Never parse it as markup.
const license = await readFile(new URL('../LICENSE', import.meta.url), 'utf8')
const html = await readFile(new URL('../ui/index.html', import.meta.url), 'utf8')
const slot = '<template id="program-license"></template>'
if (!html.includes(slot)) throw Error('Missing license template')
const safe = license.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
await writeFile(
  new URL('index.html', dest),
  html.replace(slot, () => `<template id="program-license">${safe}</template>`),
)
