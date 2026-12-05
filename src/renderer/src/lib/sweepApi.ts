import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { SweepApi } from '@shared/api'
import type { AppStats, CleanPreview, OutputEvent, StatusSnapshot, TaskResult, TaskState } from '@shared/types'

type Unlisten = () => void

function listenEvent<T>(event: string, cb: (payload: T) => void): Unlisten {
  let unlisten: Unlisten | undefined
  let cancelled = false
  void listen<T>(event, (payload) => cb(payload.payload)).then((fn) => {
    if (cancelled) fn()
    else unlisten = fn
  })
  return () => {
    cancelled = true
    unlisten?.()
  }
}

const api: SweepApi = {
  window: {
    minimize: () => {
      void invoke('window_minimize')
    },
    toggleMaximize: () => {
      void invoke('window_toggle_maximize')
    },
    close: () => {
      void invoke('window_close')
    },
    isMaximized: () => invoke<boolean>('window_is_maximized'),
    onMaximized: (cb) => listenEvent<boolean>('window:maximized', cb)
  },
  app: {
    cliInfo: () => invoke('app_cli_info'),
    openExternal: async (url) => {
      await invoke('app_open_external', { url })
    },
    version: () => invoke<string>('app_version'),
    hide: () => {
      void invoke('app_hide')
    },
    onQuitRequested: (cb) =>
      listenEvent<{ kind?: string }>('app:quit-requested', (payload) => cb(payload.kind ?? 'task')),
    quit: async () => {
      await invoke('app_quit')
    }
  },
  clean: {
    startPreview: () => invoke<number>('clean_preview_start'),
    cancelPreview: async () => {
      await invoke('clean_preview_cancel')
    },
    onPreview: (cb) => listenEvent<CleanPreview>('clean:preview', cb),
    run: () => invoke<TaskResult>('clean_run'),
    cancel: async () => {
      await invoke('clean_cancel')
    },
    onOutput: (cb) => listenEvent<OutputEvent>('clean:output', cb)
  },
  software: {
    list: (force) => invoke('software_list', { force: Boolean(force) }),
    onIcon: (cb) =>
      listenEvent<{ id: string; icon: string | null }>('software:icon', (payload) =>
        cb(payload.id, payload.icon ?? null)
      ),
    uninstall: (id) => invoke('software_uninstall', { id }),
    updates: () => invoke('software_updates'),
    startups: () => invoke('software_startups'),
    toggleStartup: (item, enabled) => invoke('software_toggle_startup', { item, enabled })
  },
  optimize: {
    run: () => invoke<TaskResult>('optimize_run'),
    cancel: async () => {
      await invoke('optimize_cancel')
    },
    onOutput: (cb) => listenEvent<OutputEvent>('optimize:output', cb)
  },
  task: {
    onState: (cb) => listenEvent<TaskState>('task:state', cb)
  },
  analyze: {
    scan: (path) => invoke('analyze_scan', { target: path ?? null }),
    disk: (path) => invoke('analyze_disk', { target: path }),
    trash: (paths) => invoke('analyze_trash', { paths }),
    open: async (path) => {
      await invoke('analyze_open', { target: path })
    },
    reveal: async (path) => {
      await invoke('analyze_reveal', { target: path })
    }
  },
  status: {
    start: async () => {
      await invoke('status_start')
    },
    stop: async () => {
      await invoke('status_stop')
    },
    onSnapshot: (cb) => listenEvent<StatusSnapshot>('status:snapshot', cb),
    onGpu: (cb) =>
      listenEvent<{
        usage: number | null
        memoryUsedMB?: number | null
        memoryTotalMB?: number | null
      }>('status:gpu', cb),
    onError: (cb) => listenEvent<string>('status:error', cb),
    hardware: () => invoke('status_hardware'),
    processIcons: (items) => invoke('status_process_icons', { items }),
    kill: (pid) => invoke('status_kill', { pid })
  },
  tray: {
    hide: () => {
      void invoke('tray_hide')
    },
    stats: () => invoke('tray_stats'),
    onStats: (cb) => listenEvent<AppStats>('stats:updated', cb),
    onShown: (cb) => listenEvent<void>('tray:shown', () => cb()),
    setKeepAwake: (on) => invoke<boolean>('tray_set_keep_awake', { on }),
    keepAwake: () => invoke<boolean>('tray_keep_awake'),
    startCleanScreen: async () => {
      await invoke('tray_clean_screen')
    },
    closeCleanScreen: async () => {
      await invoke('tray_close_clean_screen')
    },
    openMain: async () => {
      await invoke('tray_open_main')
    }
  }
}

declare global {
  interface Window {
    sweep: SweepApi
  }
}

export function installSweepApi(): void {
  if (!window.sweep) window.sweep = api
}
