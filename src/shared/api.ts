import type {
  AnalyzeResult,
  AppStats,
  CleanPreview,
  CliInfo,
  DiagnosticsInfo,
  HardwareExtra,
  HistoryPayload,
  LeftoverPayload,
  OutputEvent,
  PermissionsInfo,
  RunResult,
  Settings,
  StatusSnapshot,
  TaskResult,
  TaskState,
  UninstallApp,
  UpdateInfo,
  UpdateProgress,
  UpgradePayload,
  UpgradeProgress,
  UpdatesPayload,
  WhitelistData
} from './types'

export type Unsubscribe = () => void

export interface TrashResult {
  path: string
  ok: boolean
  error?: string
}

export interface DiskUsage {
  total: number
  free: number
  used: number
}

export interface GpuSample {
  usage: number | null
  memoryUsedMB?: number | null
  memoryTotalMB?: number | null
  /** false when the machine has no GPU monitor we can sample. */
  supported?: boolean
}

export interface SweepApi {
  window: {
    minimize(): void
    toggleMaximize(): void
    close(): void
    isMaximized(): Promise<boolean>
    onMaximized(cb: (maximized: boolean) => void): Unsubscribe
  }
  app: {
    cliInfo(): Promise<CliInfo>
    platform(): Promise<string>
    openExternal(url: string): Promise<void>
    version(): Promise<string>
    hide(): void
    onQuitRequested(cb: (kind: string) => void): Unsubscribe
    quit(): Promise<void>
    permissions(): Promise<PermissionsInfo>
    openPrivacySettings(): Promise<void>
    diagnostics(): Promise<DiagnosticsInfo>
    exportDiagnostics(): Promise<string>
    dataDir(): Promise<string | null>
    openDataDir(): Promise<void>
    pickFolder(): Promise<string | null>
  }
  update: {
    check(): Promise<UpdateInfo | null>
    install(): Promise<void>
    onProgress(cb: (progress: UpdateProgress) => void): Unsubscribe
  }
  settings: {
    get(): Promise<Settings>
    save(settings: Settings): Promise<Settings>
    onUpdated(cb: (settings: Settings) => void): Unsubscribe
  }
  whitelist: {
    get(): Promise<WhitelistData>
    add(entry: string): Promise<WhitelistData>
    remove(entry: string): Promise<WhitelistData>
  }
  history: {
    list(limit?: number): Promise<HistoryPayload>
    export(limit?: number): Promise<string>
  }
  clean: {
    startPreview(): Promise<number>
    cancelPreview(): Promise<void>
    onPreview(cb: (preview: CleanPreview) => void): Unsubscribe
    run(): Promise<TaskResult>
    cancel(): Promise<void>
    onOutput(cb: (event: OutputEvent) => void): Unsubscribe
  }
  software: {
    list(force?: boolean): Promise<UninstallApp[]>
    onIcon(cb: (id: string, icon: string | null) => void): Unsubscribe
    uninstall(id: string): Promise<RunResult>
    updates(): Promise<UpdatesPayload>
    upgrade(id: string): Promise<UpgradePayload>
    upgradeAll(ids: string[]): Promise<UpgradePayload>
    cancelUpgrade(): Promise<void>
    onUpgrade(cb: (progress: UpgradeProgress) => void): Unsubscribe
    leftovers(id: string): Promise<LeftoverPayload>
    trashLeftovers(paths: string[]): Promise<TrashResult[]>
    removeRegistry(keys: string[]): Promise<TrashResult[]>
    startups(): Promise<Array<Record<string, unknown>>>
    toggleStartup(item: Record<string, unknown>, enabled: boolean): Promise<RunResult>
  }
  optimize: {
    run(runSfc?: boolean): Promise<TaskResult>
    cancel(): Promise<void>
    onOutput(cb: (event: OutputEvent) => void): Unsubscribe
  }
  task: {
    onState(cb: (state: TaskState) => void): Unsubscribe
  }
  analyze: {
    scan(path?: string, scanId?: number): Promise<AnalyzeResult>
    cancel(): Promise<void>
    disk(path: string): Promise<DiskUsage | null>
    trash(paths: string[]): Promise<TrashResult[]>
    open(path: string): Promise<void>
    reveal(path: string): Promise<void>
  }
  status: {
    start(): Promise<void>
    stop(): Promise<void>
    onSnapshot(cb: (snapshot: StatusSnapshot) => void): Unsubscribe
    onGpu(cb: (sample: GpuSample) => void): Unsubscribe
    onError(cb: (message: string) => void): Unsubscribe
    hardware(): Promise<HardwareExtra>
    processIcons(items: Array<{ pid: number; name: string }>): Promise<Record<string, string | null>>
    kill(pid: number): Promise<RunResult>
  }
  tray: {
    hide(): void
    stats(): Promise<AppStats>
    onStats(cb: (stats: AppStats) => void): Unsubscribe
    onShown(cb: () => void): Unsubscribe
    onHidden(cb: () => void): Unsubscribe
    setKeepAwake(on: boolean): Promise<boolean>
    keepAwake(): Promise<boolean>
    startCleanScreen(): Promise<void>
    closeCleanScreen(): Promise<void>
    openMain(): Promise<void>
    openClean(): Promise<void>
    onNavigate(cb: (tab: string) => void): Unsubscribe
  }
}
