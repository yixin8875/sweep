export type TabKey = 'clean' | 'software' | 'optimize' | 'analyze' | 'status'

export interface StatusSnapshot {
  collected_at: string
  host: string
  platform: string
  uptime: string
  uptime_seconds: number
  procs: number
  hardware: {
    model: string
    cpu_model: string
    total_ram: string
    disk_size: string
    os_version: string
    refresh_rate: string
  }
  health_score: number
  health_score_msg: string
  cpu: {
    usage: number
    per_core: number[]
    per_core_estimated?: boolean
    core_count: number
    logical_cpu: number
  }
  memory: {
    used: number
    total: number
    available: number
    used_percent: number
    swap_used: number
    swap_total: number
    cached: number
    pressure: string
  }
  disks: Array<{
    mount: string
    device: string
    used: number
    total: number
    used_percent: number
    fstype: string
    external: boolean
    smart_status: string
  }>
  disk_io: { read_rate: number; write_rate: number }
  network: Array<{ name: string; rx_rate_mbs: number; tx_rate_mbs: number; ip: string }>
  network_history: { rx_history: number[]; tx_history: number[] }
  proxy: { enabled: boolean; type: string; host: string }
  batteries: Array<{
    percent: number
    status: string
    time_left: string
    health: string
    cycle_count: number
    capacity: number
  }>
  top_processes: Array<{
    pid: number
    ppid: number
    name: string
    command: string
    cpu: number
    memory: number
    memory_bytes?: number
  }>
  process_watch?: unknown
  process_alerts?: unknown
}

export interface HardwareExtra {
  cpuName?: string
  cpuClockGHz?: number
  gpuName?: string
  gpuUsage?: number | null
  gpuMemoryUsedMB?: number | null
  gpuMemoryTotalMB?: number | null
}

export interface CleanItem {
  name: string
  sizeBytes: number
  count: number
}

export interface CleanSection {
  name: string
  items: CleanItem[]
}

export interface CleanPreview {
  runId: number
  sections: CleanSection[]
  totalBytes: number
  itemCount: number
  freeBytes: number | null
  partial: boolean
  permissionLimited: boolean
  done: boolean
  error?: string
}

export type TaskStatus = 'running' | 'completed' | 'cancelled' | 'timeout' | 'failed'

export interface TaskResult {
  ok: boolean
  status: TaskStatus
  exitCode: number | null
  freedBytes: number
  summary?: string
  error?: string
  outputTail: string[]
}

export interface TaskState {
  kind: 'preview' | 'clean' | 'optimize' | 'upgrade'
  status: TaskStatus
  error?: string
}

export interface UpgradeProgress {
  id: string
  name: string
  index: number
  total: number
  status: 'running' | 'succeeded' | 'failed' | 'cancelled' | 'skipped' | string
  line?: string
  message?: string
  needsRestart: boolean
}

export interface UpgradeItemResult {
  id: string
  name: string
  ok: boolean
  status: 'succeeded' | 'failed' | 'cancelled' | 'skipped' | string
  message?: string
  needsRestart: boolean
}

export interface UpgradePayload {
  ok: boolean
  cancelled: boolean
  items: UpgradeItemResult[]
}

export interface LeftoverItem {
  path: string
  sizeBytes: number
  source: 'file' | 'registry'
  kind: string
  confidence: 'high' | 'medium' | string
  needsAdmin: boolean
  trashable: boolean
}

export interface LeftoverPayload {
  app: string
  items: LeftoverItem[]
  registryError?: string
}

export interface UninstallApp {
  name: string
  id: string
  source: string
  version: string | null
  publisher: string | null
  path: string | null
  size: string | null
  size_bytes: number | null
  icon?: string | null
  uninstallString?: string | null
  unsupportedReason?: string
}

export interface AnalyzeEntry {
  scan_status?: string
  name: string
  path: string
  size: number
  is_dir: boolean
  insight?: boolean
  cleanable?: boolean
  last_access?: string
}

export interface AnalyzeResult {
  scan_status: string
  scanId?: number
  path: string
  overview: boolean
  entries: AnalyzeEntry[]
  large_files?: Array<{ name: string; path: string; size: number }>
  total_size: number
  total_files?: number
}

export interface StartupItem {
  id: string
  name: string
  command: string
  source: 'registry' | 'folder' | 'disabled'
  origin?: 'registry' | 'folder'
  hive?: string
  scope: 'user' | 'system'
  enabled: boolean
  needs_admin?: boolean
  path?: string
  backup?: string
  label?: string
}

export interface UpdateItem {
  name: string
  id: string
  current: string
  available: string
}

export interface UpdatesPayload {
  items: UpdateItem[]
  tool: 'winget' | 'brew' | 'missing' | string
  error?: string
}

export interface AppStats {
  cleanedBytes: number
  uninstalled: number
  optimized: number
}

export interface CliInfo {
  root: string | null
  moleScript: string | null
  statusBin: string | null
  analyzeBin: string | null
  version: string | null
}

export interface RunResult {
  ok: boolean
  message?: string
  /** Uninstall only: true when the app is gone, false when its uninstaller was launched. */
  removed?: boolean
}

export interface OutputEvent {
  stream: 'out' | 'err'
  line: string
}

export interface CleanOptions {
  system: boolean
  gameMedia: boolean
  gpuShaders: boolean
}

export interface Settings {
  clean: CleanOptions
  sampleInterval: string
  autostart: boolean
  notify: boolean
  sfcPolicy: string
  language: string
  onboarded: boolean
  registryLeftovers: boolean
  autoCheckUpdates: boolean
}

export interface UpdateInfo {
  currentVersion: string
  version: string
  date?: string
  body?: string
}

export interface UpdateProgress {
  phase: 'downloading' | 'installing' | string
  downloaded: number
  total?: number | null
}

export interface WhitelistData {
  path: string
  entries: string[]
  exists: boolean
}

export interface PermissionsInfo {
  isAdmin: boolean
  fullDiskAccess: boolean | null
  cliFound: boolean
  cliVersion: string | null
  platform: string
}

export interface DiagnosticsInfo {
  appVersion: string
  platform: string
  arch: string
  cli: CliInfo
  dataDir: string | null
  logDir: string | null
  whitelistPath: string
  settings: Settings
}

export interface HistoryActionCounts {
  removed?: number
  recycled?: number
  uninstalled?: number
  skipped?: number
  failed?: number
  other?: number
}

export interface HistorySession {
  command: string
  run_id?: string
  started_at: string
  operation_count: number
  actions: HistoryActionCounts
}

export interface HistoryOperation {
  timestamp: string
  command: string
  run_id?: string
  action: string
  path: string
  detail: string
}

export interface HistoryPayload {
  logs?: { operations?: string }
  limit?: number
  sessions: HistorySession[]
  operations: HistoryOperation[]
}
