import { useEffect, useMemo, useState } from 'react'
import type { AppStats, StatusSnapshot } from '@shared/types'
import { CoreBars, MiniBar, Sparkline } from './Charts'
import {
  formatBytes,
  formatPercent,
  formatRate,
  formatUptime,
  healthLabel,
  pressureLabel,
  shortCpuModel
} from '../lib/format'

const EMPTY_STATS: AppStats = { cleanedBytes: 0, uninstalled: 0, optimized: 0 }

function compactGB(bytes: number | null | undefined): string {
  if (!bytes || bytes <= 0) return '0 GB'
  const gb = bytes / 1024 ** 3
  return gb >= 10 ? `${Math.round(gb)} GB` : `${Number(gb.toFixed(1))} GB`
}

function splitValue(text: string): [string, string] {
  const index = text.lastIndexOf(' ')
  if (index < 0) return [text, '']
  return [text.slice(0, index), text.slice(index + 1)]
}

export function TrayPanel(): JSX.Element {
  const [snapshot, setSnapshot] = useState<StatusSnapshot | null>(null)
  const [stats, setStats] = useState<AppStats>(EMPTY_STATS)
  const [keepAwake, setKeepAwake] = useState(false)
  const [gpuHistory, setGpuHistory] = useState<number[]>([])
  const [gpuUsage, setGpuUsage] = useState<number | null>(null)
  const [gpuSupported, setGpuSupported] = useState<boolean | null>(null)

  useEffect(() => {
    // The panel webview stays alive while hidden; only hold a status sampling
    // reference while it is actually on screen.
    let acquired = false
    const acquire = (): void => {
      if (acquired) return
      acquired = true
      void window.sweep.status.start().catch(() => undefined)
    }
    const release = (): void => {
      if (!acquired) return
      acquired = false
      void window.sweep.status.stop().catch(() => undefined)
    }
    acquire()
    void window.sweep.tray.stats().then(setStats).catch(() => undefined)
    void window.sweep.tray.keepAwake().then(setKeepAwake).catch(() => undefined)
    const offSnapshot = window.sweep.status.onSnapshot(setSnapshot)
    const offGpu = window.sweep.status.onGpu((sample) => {
      if (sample.supported === false) {
        setGpuSupported(false)
        setGpuUsage(null)
        return
      }
      if (sample.supported === true) setGpuSupported(true)
      if (sample.usage == null) return
      setGpuUsage(sample.usage)
      setGpuHistory((history) => [...history.slice(-47), sample.usage ?? 0])
    })
    const offStats = window.sweep.tray.onStats(setStats)
    const offShown = window.sweep.tray.onShown(() => {
      acquire()
      void window.sweep.tray.stats().then(setStats).catch(() => undefined)
    })
    const offHidden = window.sweep.tray.onHidden(release)
    return () => {
      offSnapshot()
      offGpu()
      offStats()
      offShown()
      offHidden()
      release()
    }
  }, [])

  const primaryDisk = useMemo(() => {
    const disks = snapshot?.disks ?? []
    if (disks.length === 0) return null
    return disks.slice().sort((a, b) => b.total - a.total)[0]
  }, [snapshot])

  const primaryNetwork = useMemo(() => {
    const nets = snapshot?.network ?? []
    if (nets.length === 0) return null
    return (
      nets.find((net) => net.ip && net.ip !== '—') ??
      nets.slice().sort((a, b) => b.rx_rate_mbs - a.rx_rate_mbs)[0]
    )
  }, [snapshot])

  const cpu = snapshot?.cpu
  const memory = snapshot?.memory
  const battery = snapshot?.batteries?.[0] ?? null
  const netRx = primaryNetwork?.rx_rate_mbs ?? 0
  const netTx = primaryNetwork?.tx_rate_mbs ?? 0
  const readRate = snapshot?.disk_io?.read_rate ?? 0
  const writeRate = snapshot?.disk_io?.write_rate ?? 0
  const ioRate = readRate + writeRate
  const gpuValue = gpuUsage ?? 0
  const gpuUnsupported = gpuSupported === false
  const diskFree = primaryDisk ? Math.max(0, primaryDisk.total - primaryDisk.used) : 0
  const [netValue, netUnit] = splitValue(formatRate(netRx))
  const [ioValue, ioUnit] = splitValue(formatRate(ioRate))
  const rxHistory = snapshot?.network_history?.rx_history?.slice(-36) ?? []
  const netHistory = rxHistory.length > 0 ? rxHistory : [0, netRx]
  const procs = useMemo(() => {
    const groups = new Map<string, { name: string; memory: number; cpu: number }>()
    for (const proc of snapshot?.top_processes ?? []) {
      const key = proc.name.toLowerCase()
      const group = groups.get(key)
      if (group) {
        group.memory += proc.memory_bytes ?? 0
        group.cpu += proc.cpu
      } else {
        groups.set(key, { name: proc.name, memory: proc.memory_bytes ?? 0, cpu: proc.cpu })
      }
    }
    return [...groups.values()].sort((a, b) => b.memory - a.memory).slice(0, 5)
  }, [snapshot])
  const loadLabel = (percent: number): string =>
    percent >= 70 ? '高负载' : percent >= 35 ? '中等' : '低负载'

  const toggleKeepAwake = async (): Promise<void> => {
    try {
      setKeepAwake(await window.sweep.tray.setKeepAwake(!keepAwake))
    } catch {
      // Keep the previous state; the tray window has no toast host.
    }
  }

  return (
    <div className="tray-shell">
      <div className="tray-panel">
        <div
          className="tray-health"
          onClick={() => void window.sweep.tray.openMain().catch(() => undefined)}
        >
          <img className="tray-sun" src="planets/sun.webp" alt="" draggable={false} />
          <div style={{ minWidth: 0 }}>
            <div className="tray-score">
              {snapshot ? Math.round(snapshot.health_score) : '—'}
              <span>{snapshot ? healthLabel(snapshot.health_score) : '正在采集'}</span>
            </div>
            <div className="tray-chips">
              {snapshot ? (
                <>
                  <span className="tray-chip">
                    {shortCpuModel(snapshot.hardware?.cpu_model) || 'CPU'}
                  </span>
                  <span className="tray-chip">{snapshot.hardware?.total_ram || '—'}</span>
                  <span className="tray-chip">{snapshot.hardware?.os_version || ''}</span>
                  <span className="tray-chip">
                    已运行 {(formatUptime(snapshot.uptime_seconds) || '—').replace(/\s+/g, '')}
                  </span>
                </>
              ) : (
                <span className="tray-chip">正在读取系统状态…</span>
              )}
            </div>
          </div>
        </div>

        <div className="tray-grid">
          <div className="tray-card">
            <div className="tray-card-head">
              CPU
              <span className="badge">{cpu ? `${cpu.core_count} 核` : '—'}</span>
            </div>
            <div className="tray-value">
              {cpu ? formatPercent(cpu.usage) : '—'}
              <span className="unit">%</span>
            </div>
            <div style={{ marginTop: 'auto', paddingTop: 10 }}>
              <CoreBars cores={(cpu?.per_core ?? []).slice(0, 16)} />
            </div>
            <div className="tray-foot">
              {cpu ? `${loadLabel(cpu.usage)} · ${cpu.core_count} 核` : '等待采集…'}
            </div>
          </div>

          <div className="tray-card">
            <div className="tray-card-head">
              GPU
              <span className="badge">
                {gpuUnsupported ? '不支持' : gpuUsage == null ? '未检测' : `${formatPercent(gpuValue)}%`}
              </span>
            </div>
            <div className="tray-value">
              {gpuUnsupported || gpuUsage == null ? '—' : formatPercent(gpuValue)}
              {!gpuUnsupported && gpuUsage != null ? <span className="unit">%</span> : null}
            </div>
            <div style={{ marginTop: 'auto', paddingTop: 8 }}>
              {gpuUsage != null ? (
                <Sparkline
                  data={gpuHistory.length > 1 ? gpuHistory : [0, gpuValue]}
                  color="#d8c47a"
                  height={26}
                />
              ) : null}
            </div>
            <div className="tray-foot">
              {gpuUnsupported ? '未检测到受支持的 GPU' : loadLabel(gpuValue)}
            </div>
          </div>

          <div className="tray-card">
            <div className="tray-card-head">
              内存
              <span className="badge">{memory ? pressureLabel(memory.used_percent) : '—'}</span>
            </div>
            <div className="tray-value">
              {memory ? formatPercent(memory.used_percent) : '—'}
              <span className="unit">%</span>
            </div>
            <div style={{ marginTop: 'auto', paddingTop: 12 }}>
              <MiniBar percent={memory?.used_percent ?? 0} tone="gold" />
            </div>
            <div className="tray-foot">
              {memory ? `${compactGB(memory.used)} / ${compactGB(memory.total)}` : '等待采集…'}
            </div>
          </div>

          <div className="tray-card">
            <div className="tray-card-head">
              可用空间
              <span className="badge">{primaryDisk ? compactGB(primaryDisk.total) : '—'}</span>
            </div>
            <div className="tray-value">{primaryDisk ? compactGB(diskFree) : '—'}</div>
            <div style={{ marginTop: 'auto', paddingTop: 12 }}>
              <MiniBar percent={primaryDisk?.used_percent ?? 0} tone="blue" />
            </div>
            <div className="tray-foot">
              {primaryDisk
                ? `已用 ${compactGB(primaryDisk.used)} · ${Math.round(primaryDisk.used_percent)}%`
                : '等待采集…'}
            </div>
          </div>

          <div className="tray-card">
            <div className="tray-card-head">
              网络
              <span className="badge">{primaryNetwork?.name ?? '—'}</span>
            </div>
            <div className="tray-value">
              {netValue}
              <span className="unit">{netUnit}</span>
            </div>
            <div style={{ marginTop: 'auto', paddingTop: 6 }}>
              <Sparkline
                data={netHistory}
                color="#7fb7a6"
                height={26}
                maxValue={Math.max(...netHistory, netRx, 0.05)}
              />
            </div>
            <div className="tray-foot">上传 {formatRate(netTx)}</div>
          </div>

          <div className="tray-card">
            <div className="tray-card-head">
              磁盘活动
              <span className="badge">{primaryDisk?.mount ?? 'I/O'}</span>
            </div>
            <div className="tray-value">
              {ioValue}
              <span className="unit">{ioUnit}</span>
            </div>
            <div style={{ marginTop: 'auto', paddingTop: 12 }}>
              <MiniBar percent={Math.min(100, ioRate * 8)} tone="blue" />
            </div>
            <div className="tray-foot">
              读 {formatRate(readRate)} · 写 {formatRate(writeRate)}
            </div>
          </div>

          <div className="tray-card wide">
            <div className="tray-card-head">
              电池
              <span className="badge">{battery ? `健康 ${battery.health || '—'}` : '未检测'}</span>
            </div>
            <div className="tray-value">
              {battery ? formatPercent(battery.percent) : '—'}
              {battery ? <span className="unit">%</span> : null}
            </div>
            <div className="tray-foot" style={{ paddingTop: 6 }}>
              {battery
                ? `${battery.status || '状态未知'}${battery.time_left ? ` · 剩余 ${battery.time_left}` : ''}`
                : '此设备未检测到电池'}
            </div>
          </div>
        </div>

        <div className="tray-procs">
          <div className="tray-procs-head">
            <span>高占用进程</span>
            <span>内存 · %CPU</span>
          </div>
          {procs.map((proc) => (
            <div className="tray-proc" key={proc.name}>
              <span>{proc.name}</span>
              <span>{formatBytes(proc.memory) || `${formatPercent(proc.memory)}%`}</span>
              <span>{formatPercent(proc.cpu)}</span>
            </div>
          ))}
          {procs.length === 0 ? <div className="tray-foot">正在采集进程…</div> : null}
        </div>

        <div className="tray-actions">
          <button
            className={keepAwake ? 'tray-action active' : 'tray-action'}
            onClick={() => void toggleKeepAwake()}
            aria-pressed={keepAwake}
          >
            <svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round">
              <circle cx="8" cy="8" r="3.2" />
              <path d="M8 1.4v1.6M8 13v1.6M1.4 8H3M13 8h1.6M3.4 3.4L4.5 4.5M11.5 11.5l1.1 1.1M12.6 3.4L11.5 4.5M4.5 11.5l-1.1 1.1" />
            </svg>
            常亮
          </button>
          <button
            className="tray-action"
            onClick={() => void window.sweep.tray.openClean().catch(() => undefined)}
          >
            <svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round">
              <path d="M2.5 12.5h11M4 12.5V7.2l4-3.2 4 3.2v5.3M6.4 12.5V9.4h3.2v3.1" />
            </svg>
            打开清理
          </button>
          <button
            className="tray-action"
            onClick={() => void window.sweep.tray.startCleanScreen().catch(() => undefined)}
          >
            <svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round">
              <path d="M3 3l10 10M6.4 2.2l7.4 7.4-2.1 2.1L4.3 4.3z" />
            </svg>
            清洁屏幕
          </button>
        </div>

        <div className="tray-stats">
          <div className="tray-stat">
            <strong>{formatBytes(stats.cleanedBytes)}</strong>
            <span>已清理</span>
          </div>
          <div className="tray-stat">
            <strong>{stats.uninstalled}</strong>
            <span>已卸载</span>
          </div>
          <div className="tray-stat">
            <strong>{stats.optimized}</strong>
            <span>已优化</span>
          </div>
        </div>
      </div>
    </div>
  )
}
