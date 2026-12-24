const paths: Record<string, string> = {
  search: 'M19.5 19.5l-4.4-4.4M16.8 10a6.8 6.8 0 11-13.6 0 6.8 6.8 0 1113.6 0',
  album:
    'M4 3h16a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM17.4 12a5.4 5.4 0 1 0-10.8 0 5.4 5.4 0 1 0 10.8 0M12 12h.1',
  songs:
    'M8 17V6l12-3v12M8 9l12-3M8 17.7c0 3-6 4.8-6 1.4s6-4.2 6-1.4zM20 14.7c0 3-6 4.8-6 1.4s6-4.2 6-1.4z',
  artists:
    'M14 7a4 4 0 1 0-8 0 4 4 0 1 0 8 0ZM3 20v-1a6 5 0 0 1 6-5h2a6 5 0 0 1 6 5v1M17 4c4 1 4 6 0 7m1 4q4 1 3 5',
  genres: 'M3 4h7v7H3zM15 3l6 4-6 4zM10 17.5A3.5 3.5 0 1 0 3 17.5a3.5 3.5 0 1 0 7 0m4-2h7m-7 4h7',
  folders: 'M2 7V5h7l2 2h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2ZM2 10h20',
  heart:
    'M20.8 5.6a5.5 5.5 0 0 0-8 0l-.8.9-.9-.9a5.5 5.5 0 0 0-8 7.6L12 21l8.8-7.8a5.5 5.5 0 0 0 0-7.6Z',
  grid: 'M3 3h7v7H3ZM14 3h7v7h-7ZM3 14h7v7H3ZM14 14h7v7h-7Z',
  list: 'M3 5h1m4 0h13M3 12h1m4 0h13M3 19h1m4 0h13',
  chev: 'M6 9l6 6 6-6',
  plus: 'M12 5v14M5 12h14',
  x: 'M6 6l12 12M6 18 18 6',
  left: 'M14.5 5 8 12l6.5 7',
  right: 'M9 5l6.5 7L9 19',
  sliders:
    'M3 7h5m4 0h9M3 17h10m4 0h4M12 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0',
  q: 'M3 5h18M3 11h10M3 17h8M17 13l5 4-5 4z',
  panel: 'M3 4h18v16H3zM15 4v16',
  disk: 'M3 13l3-9h12l3 9v6H3ZM3 13h18M17 16h.1',
  sound: 'M3 9h4l5-4v14l-5-4H3ZM16 8q4 4 0 8M19 5q7 7 0 14',
  wave: 'M2 10v5m5-9v12m5-16v20m5-15v10m5-7v4',
  shuffle: 'M3 6h3c5 0 7 12 12 12h3M18 15l3 3-3 3M3 18h3q2 0 4-3M14 9q2-3 4-3h3M18 3l3 3-3 3',
  repeat: 'M5 16q-2 0-2-5 0-6 5-6h12m-3-3 3 3-3 3M19 8q2 0 2 5 0 6-5 6H4m3 3-3-3 3-3',
  bolt: 'M5 6h4v12H5zm15 0L10 12l10 6z',
  next: 'M19 6h-4v12h4zM4 6l10 6-10 6z',
  play: 'M8 5L19 12 8 19z',
  more: 'M5 12h.2M12 12h.2M19 12h.2',
  up: 'M12 16V3M7 8l5-5 5 5M3 15v5h18v-5',
  down: 'M6 9l6 6 6-6',
  up2: 'M6 15l6-6 6 6',
  check: 'M4 12l5 5L20 6',
  refresh: 'M21 8v-5l-3 3A9 9 0 1 0 21 15M21 8h-5',
  clock: 'M21 12a9 9 0 1 0-18 0 9 9 0 0 0 18 0M12 6v6l4 2',
  addfolder: 'M2 6V4h7l2 2h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2ZM12 10v7M8.5 13.5h7',
  musicfile: 'M14 2H5v20h14V7ZM14 2v5h5M14 10v6a2.5 2 0 1 1-2.5-2H14M14 10l2 1',
  mute: 'M3 9h4l5-4v14l-5-4H3ZM17 9l5 6m0-6-5 6',
  pause: 'M7 5h3v14H7zM14 5h3v14h-3z',
  text: 'M4 5h16M4 10h12M4 15h16M4 20h9',
  playNext: 'M3 5h18M3 10h10M3 15h8M18 12v8m-4-4h8',
  edit: 'M4 16 17 3l4 4L8 20l-5 1zm10-10 4 4',
  delete: 'M3 5h18m-12 0V3h6v2M6 5l1 16h10l1-16M10 10v6m4-6v6',
  warn: 'M12 3 2 21h20ZM12 9v5m0 3h.1',
  back: 'M20 12H4l6-6m-6 6 6 6',
  info: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v6m0-10h.1',
  mix: 'M3 6h4c6 0 5 12 11 12h3m-4-4 4 4-4 4M3 18h4l3-4M14 8l3-2h4l-4-4M21 6l-4 4',
  repeat1: 'M4 15V8q0-3 3-3h12l-3-3m4 7v7q0 3-3 3H5l3 3M10 11l2-2v6',
  plusBox: 'M3 4h18v16H3ZM8 12h8m-4-4v8',
  settings:
    'M4 7h5m4 0h7M4 17h9m4 0h3M13 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0',
}
export const icon = (k: string, n = 20, f = false) =>
  '<svg width="' +
  n +
  '" height="' +
  n +
  '" viewBox="0 0 24 24" fill="' +
  (f ? 'currentColor' : 'none') +
  '" stroke="currentColor" stroke-width="' +
  (k === 'more' ? 3 : 1.65) +
  '" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="' +
  paths[k] +
  '"/></svg>'
export const logo =
  '<svg width="32" height="32" viewBox="0 0 32 32" fill="none" aria-hidden="true"><g stroke="currentColor" stroke-width="3.9" stroke-linecap="round"><path d="M3 14v5m6-11v16m6-20v24m6-20v15m6-11v7"/></g><circle fill="var(--text)" cx="26.9" cy="25" r="2.15"/></svg>'
