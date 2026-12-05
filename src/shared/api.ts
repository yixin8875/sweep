import type {
  AnalyzeResult,
  AppStats,
  CleanPreview,
  CliInfo,
  HardwareExtra,
  OutputEvent,
  RunResult,
  StatusSnapshot,
  UninstallApp,
  UpdateItem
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
    openExternal(url: string): Promise<void>
    version(): Promise<string>
    hide(): void
  }
  clean: {
    startPreview(): Promise<void>
    cancelPreview(): Promise<void>
    onPreview(cb: (preview: CleanPreview) => void): Unsubscribe
    run(): Promise<{ ok: boolean; freedBytes: number; code: number | null }>
    cancel(): Promise<void>
    onOutput(cb: (event: OutputEvent) => void): Unsubscribe
  }
  software: {
    list(force?: boolean): Promise<UninstallApp[]>
    onIcon(cb: (id: string, icon: string | null) => void): Unsubscribe
    uninstall(id: string): Promise<RunResult>
    updates(): Promise<UpdateItem[]>
    startups(): Promise<Array<Record<string, unknown>>>
    toggleStartup(item: Record<string, unknown>, enabled: boolean): Promise<RunResult>
  }
  optimize: {
    run(): Promise<{ ok: boolean; code: number | null }>
    cancel(): Promise<void>
    onOutput(cb: (event: OutputEvent) => void): Unsubscribe
  }
  analyze: {
    scan(path?: string): Promise<AnalyzeResult>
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
    setKeepAwake(on: boolean): Promise<boolean>
    keepAwake(): Promise<boolean>
    startCleanScreen(): Promise<void>
    closeCleanScreen(): Promise<void>
    openMain(): Promise<void>
  }
}
