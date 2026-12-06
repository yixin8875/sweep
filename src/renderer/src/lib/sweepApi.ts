import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { SweepApi } from '@shared/api'
import type {
  AppStats,
  CleanPreview,
  DiagnosticsInfo,
  HistoryPayload,
  LeftoverPayload,
  OutputEvent,
  PermissionsInfo,
  Settings,
  StatusSnapshot,
  TaskResult,
  TaskState,
  UpdateInfo,
  UpdateProgress,
  UpgradePayload,
  UpgradeProgress,
  WhitelistData
} from '@shared/types'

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
    platform: () => invoke<string>('app_platform'),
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
    },
    permissions: () => invoke<PermissionsInfo>('app_permissions'),
    openPrivacySettings: async () => {
      await invoke('app_open_privacy_settings')
    },
    diagnostics: () => invoke<DiagnosticsInfo>('app_diagnostics'),
    exportDiagnostics: () => invoke<string>('app_export_diagnostics'),
    dataDir: () => invoke<string | null>('app_data_dir'),
    openDataDir: async () => {
      await invoke('app_open_data_dir')
    },
    pickFolder: () => invoke<string | null>('pick_folder')
  },
  update: {
    check: () => invoke<UpdateInfo | null>('app_update_check'),
    install: () => invoke('app_update_install'),
    onProgress: (cb) => listenEvent<UpdateProgress>('update:progress', cb)
  },
  settings: {
    get: () => invoke<Settings>('settings_get'),
    save: (settings) => invoke<Settings>('settings_save', { settings }),
    onUpdated: (cb) => listenEvent<Settings>('settings:updated', cb)
  },
  whitelist: {
    get: () => invoke<WhitelistData>('whitelist_get'),
    add: (entry) => invoke<WhitelistData>('whitelist_add', { entry }),
    remove: (entry) => invoke<WhitelistData>('whitelist_remove', { entry })
  },
  history: {
    list: (limit) => invoke<HistoryPayload>('app_history', { limit: limit ?? null }),
    export: (limit) => invoke<string>('app_history_export', { limit: limit ?? null })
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
    upgrade: (id) => invoke<UpgradePayload>('software_upgrade', { id }),
    upgradeAll: (ids) => invoke<UpgradePayload>('software_upgrade_all', { ids }),
    cancelUpgrade: async () => {
      await invoke('software_cancel_upgrade')
    },
    onUpgrade: (cb) => listenEvent<UpgradeProgress>('software:upgrade', cb),
    leftovers: (id) => invoke<LeftoverPayload>('software_leftovers', { id }),
    trashLeftovers: (paths) => invoke('software_trash_leftovers', { paths }),
    removeRegistry: (keys) => invoke('software_remove_registry', { keys }),
    startups: () => invoke('software_startups'),
    toggleStartup: (item, enabled) => invoke('software_toggle_startup', { item, enabled })
  },
  optimize: {
    run: (runSfc) => invoke<TaskResult>('optimize_run', { runSfc: runSfc ?? null }),
    cancel: async () => {
      await invoke('optimize_cancel')
    },
    onOutput: (cb) => listenEvent<OutputEvent>('optimize:output', cb)
  },
  task: {
    onState: (cb) => listenEvent<TaskState>('task:state', cb)
  },
  analyze: {
    scan: (path, scanId) => invoke('analyze_scan', { target: path ?? null, scanId: scanId ?? null }),
    cancel: async () => {
      await invoke('analyze_cancel')
    },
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
        supported?: boolean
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
    onHidden: (cb) => listenEvent<void>('tray:hidden', () => cb()),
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
    },
    openClean: async () => {
      await invoke('tray_open_clean')
    },
    onNavigate: (cb) => listenEvent<string>('app:navigate', cb)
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
