import type { Library, Session, Settings, Line } from './model.js'

declare global {
  interface Window {
    __TAURI__: {
      core: { invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> }
      event: { listen<T>(name: string, cb: (ev: { payload: T }) => void): Promise<() => void> }
    }
  }
}
export type Control =
  | { type: 'replace'; ids: number[]; index: number }
  | { type: 'append' | 'play_next'; ids: number[] }
  | { type: 'jump' | 'remove'; index: number }
  | { type: 'move'; from: number; to: number }
  | { type: 'seek'; ms: number }
  | { type: 'adjust'; delta: number }
  | { type: 'volume'; level: number }
  | {
      type: 'next' | 'previous' | 'toggle' | 'play' | 'pause' | 'clear' | 'repeat' | 'shuffle' | 'stop'
    }

const invoke = <T>(cmd: string, args?: Record<string, unknown>) =>
  window.__TAURI__.core.invoke<T>(cmd, args)
export const listen = <T>(name: string, cb: (payload: T) => void) =>
  window.__TAURI__.event.listen<T>(name, (ev) => cb(ev.payload))
export const api = {
  library: () => invoke<Library>('library'),
  session: () => invoke<Session>('session'),
  control: (action: Control) => invoke<void>('control', { action }),
  preferences: () => invoke<Settings>('preferences'),
  savePreferences: (value: Settings) => invoke<void>('save_preferences', { value }),
  favorite: (id: number, on: boolean) => invoke<void>('favorite', { id, on }),
  playlist: (name: string, id?: number) => invoke<number>('playlist', { name, id }),
  membership: (playlist: number, track: number, on: boolean) =>
    invoke<void>('membership', { playlist, track, on }),
  deletePlaylist: (id: number) => invoke<void>('delete_playlist', { id }),
  choose: (kind: 'folder' | 'files' | 'locate', id?: number) => invoke<boolean>('choose', { kind, id }),
  rescan: () => invoke<void>('rescan'),
  stopWatching: (root: string) => invoke<void>('stop_watching', { root }),
  forget: (id: number) => invoke<void>('forget', { id }),
  search: (query: string) => invoke<number[]>('search', { query }),
  cover: (key: string) => invoke<string>('cover', { key }),
  lyrics: (id: number) => invoke<Line[]>('lyrics', { id }),
}
