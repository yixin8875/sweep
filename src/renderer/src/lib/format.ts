const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB', 'PB']

export function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min
  return Math.min(max, Math.max(min, value))
}

export function formatBytes(bytes: number | null | undefined, digits = 1): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return '0 B'
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < BYTE_UNITS.length - 1) {
    value /= 1024
    unit += 1
  }
  const rounded = unit === 0 ? Math.round(value) : Number(value.toFixed(digits))
  return `${rounded} ${BYTE_UNITS[unit]}`
}

export function formatGB(bytes: number | null | undefined, digits = 0): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return '0 GB'
  const gb = bytes / 1024 ** 3
  if (gb >= 100) return `${Math.round(gb)} GB`
  return `${Number(gb.toFixed(digits || 1))} GB`
}

export function formatRate(megabytesPerSecond: number | null | undefined): string {
  if (megabytesPerSecond == null || !Number.isFinite(megabytesPerSecond) || megabytesPerSecond <= 0) {
    return '0 KB/s'
  }
  if (megabytesPerSecond < 1) return `${Math.round(megabytesPerSecond * 1024)} KB/s`
  return `${Number(megabytesPerSecond.toFixed(1))} MB/s`
}

export function formatPercent(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value) || value <= 0) return '0'
  if (value < 10) return String(Math.round(value * 10) / 10)
  return String(Math.round(value))
}

export function formatUptime(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds <= 0) return ''
  const days = Math.floor(seconds / 86400)
  const hours = Math.floor((seconds % 86400) / 3600)
  const minutes = Math.floor((seconds % 3600) / 60)
  if (days > 0) return hours > 0 ? `${days} 天 ${hours} 小时` : `${days} 天`
  if (hours > 0) return minutes > 0 ? `${hours} 小时 ${minutes} 分` : `${hours} 小时`
  return `${Math.max(1, minutes)} 分钟`
}

export function shortCpuModel(model: string | null | undefined): string {
  if (!model) return ''
  const core = model.match(/i[3579][- ]\d{4,5}[A-Z]{0,3}/i)
  if (core) return core[0].replace(/\s+/, '-')
  const ultra = model.match(/Ultra\s+[579]\s+\d{3}[A-Z]{0,2}/i)
  if (ultra) return ultra[0]
  const ryzen = model.match(/Ryzen\s+[3579]\s+\d{4}[A-Z]{0,3}/i)
  if (ryzen) return ryzen[0]
  return model
    .replace(/\(R\)|\(TM\)|CPU|Processor|@.*$/gi, '')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 22)
}

export function gbFromBytes(bytes: number | null | undefined): number {
  if (bytes == null || !Number.isFinite(bytes)) return 0
  return bytes / 1024 ** 3
}

export function healthLabel(score: number): string {
  if (score >= 90) return '很好'
  if (score >= 75) return '良好'
  if (score >= 60) return '一般'
  return '欠佳'
}

export function pressureLabel(percent: number): string {
  if (percent >= 88) return '压力较高'
  if (percent >= 70) return '压力偏高'
  return '压力正常'
}

/** Turn the CLI's SMART string into a short, user-facing label. */
export function smartLabel(status: string | null | undefined): string {
  const raw = (status ?? '').trim()
  if (!raw || raw === '—' || raw === '-') return ''
  const value = raw.toLowerCase()
  if (/(fail|bad|critical|警告|异常)/.test(value)) return 'SMART 预警'
  if (/(ok|good|verified|healthy|normal|pass|正常)/.test(value)) return 'SMART 正常'
  return `SMART ${raw}`
}
