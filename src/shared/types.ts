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
  kind: 'preview' | 'clean' | 'optimize'
  status: TaskStatus
  error?: string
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
}

export interface OutputEvent {
  stream: 'out' | 'err'
  line: string
}
