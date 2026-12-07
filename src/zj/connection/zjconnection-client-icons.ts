// ZJ 定制：按客户端侧栏的进程/应用图标缓存与批量 IPC 拉取。
// 图标按 facet key 缓存在会话内存中；仅对尚未查询过的进程 key 批量调用后端，不随连接计数刷新重复请求。
// eslint-disable-next-line no-restricted-imports -- ZJ 自有命令没有生成到 bindings 里，直接调用
import { invoke } from '@tauri-apps/api/core'
import { useEffect, useSyncExternalStore } from 'react'

const MAX_CACHE_ENTRIES = 512

const iconCache = new Map<string, string | null>()
const inFlight = new Set<string>()
const listeners = new Set<() => void>()
let version = 0

const notify = () => {
  version += 1
  listeners.forEach((listener) => listener())
}

const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

const getSnapshot = () => version

const storeIcon = (key: string, value: string | null) => {
  if (iconCache.size >= MAX_CACHE_ENTRIES && !iconCache.has(key)) {
    const oldest = iconCache.keys().next().value
    if (oldest !== undefined) iconCache.delete(oldest)
  }
  iconCache.set(key, value)
}

export const isZjProcessIconKey = (key: string) =>
  key.startsWith('app-bundle:') ||
  key.startsWith('process-path:') ||
  key.startsWith('process-name:')

export const getCachedZjClientIcon = (key: string): string | null | undefined =>
  iconCache.get(key)

export const markZjClientIconBroken = (key: string) => {
  if (iconCache.get(key) === null) return
  storeIcon(key, null)
  notify()
}

export const requestZjClientIcons = (keys: readonly string[]) => {
  const missing: string[] = []
  const seen = new Set<string>()
  for (const key of keys) {
    if (
      !isZjProcessIconKey(key) ||
      seen.has(key) ||
      iconCache.has(key) ||
      inFlight.has(key)
    ) {
      continue
    }
    seen.add(key)
    inFlight.add(key)
    missing.push(key)
  }
  if (!missing.length) return

  void invoke<Record<string, string | null>>('zj_process_icons', {
    keys: missing,
  })
    .then((result) => {
      for (const key of missing) {
        inFlight.delete(key)
        const value =
          result && typeof result[key] === 'string' && result[key]
            ? result[key]
            : null
        storeIcon(key, value)
      }
      notify()
    })
    .catch(() => {
      for (const key of missing) {
        inFlight.delete(key)
        storeIcon(key, null)
      }
      notify()
    })
}

/** 订阅侧栏客户端图标缓存，并按需批量拉取未缓存的进程图标。 */
export const useZjClientIcons = (keys: readonly string[]) => {
  useSyncExternalStore(subscribe, getSnapshot, getSnapshot)
  const missingSignature = keys
    .filter(
      (key) =>
        isZjProcessIconKey(key) && !iconCache.has(key) && !inFlight.has(key),
    )
    .join('\0')

  useEffect(() => {
    if (!missingSignature) return
    requestZjClientIcons(missingSignature.split('\0'))
  }, [missingSignature])

  return getCachedZjClientIcon
}
