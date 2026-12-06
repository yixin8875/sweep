import { useEffect, useMemo, useRef, useState } from 'react'
import type { HardwareExtra, StatusSnapshot } from '@shared/types'
import { CoreBars, MiniBar, Sparkline } from '../components/Charts'
import { Modal } from '../components/Modal'
import {
  formatBytes,
  formatGB,
  formatPercent,
  formatRate,
  formatUptime,
  healthLabel,
  pressureLabel,
  shortCpuModel,
  smartLabel
} from '../lib/format'
import { toast } from '../lib/toast'

interface StatusScreenProps {
  active: boolean
}

type IconKind =
  | 'health'
  | 'cpu'
  | 'gpu'
  | 'memory'
  | 'battery'
  | 'disk'
  | 'network'
  | 'activity'

function CardIcon({ kind }: { kind: IconKind }): JSX.Element {
  const common = {
    width: 14,
    height: 14,
    viewBox: '0 0 16 16',
    fill: 'none',
    stroke: 'currentColor',
    strokeWidth: 1.25,
    strokeLinecap: 'round' as const,
    strokeLinejoin: 'round' as const
  }
  switch (kind) {
    case 'health':
      return (
        <svg {...common}>
          <path d="M8 1.6l1.3 3.1 3.1 1.3-3.1 1.3L8 10.4 6.7 7.3 3.6 6l3.1-1.3z" />
          <path d="M8 10.4v4M4.2 12.2l1.5 1.6M11.8 12.2l-1.5 1.6" />
        </svg>
      )
    case 'cpu':
      return (
        <svg {...common}>
          <rect x="3.5" y="3.5" width="9" height="9" rx="1.6" />
          <rect x="6.4" y="6.4" width="3.2" height="3.2" rx="0.6" />
          <path d="M6 1.6v1.9M10 1.6v1.9M6 12.5v1.9M10 12.5v1.9M1.6 6h1.9M1.6 10h1.9M12.5 6h1.9M12.5 10h1.9" />
        </svg>
      )
    case 'gpu':
      return (
        <svg {...common}>
          <rect x="2" y="4" width="12" height="8" rx="1.4" />
          <circle cx="6" cy="8" r="1.8" />
          <path d="M10 6.5h2M10 9.5h2M4 12v2M12 12v2" />
        </svg>
      )
    case 'memory':
      return (
        <svg {...common}>
          <rect x="2" y="4.5" width="12" height="6" rx="1.2" />
          <path d="M4.5 10.5v2M7 10.5v2M9.5 10.5v2M12 10.5v2M5 6.8v1.4M8 6.8v1.4M11 6.8v1.4" />
        </svg>
      )
    case 'battery':
      return (
        <svg {...common}>
          <rect x="1.8" y="5" width="10.4" height="6" rx="1.4" />
          <path d="M14.2 7v2" />
          <path d="M4 7.2v1.6M6.2 7.2v1.6" />
        </svg>
      )
    case 'disk':
      return (
        <svg {...common}>
          <rect x="2" y="3.5" width="12" height="9" rx="1.6" />
          <path d="M2 8.5h12" />
          <circle cx="11.6" cy="10.6" r="0.6" fill="currentColor" stroke="none" />
        </svg>
      )
    case 'network':
      return (
        <svg {...common}>
          <circle cx="8" cy="8" r="6" />
          <path d="M2 8h12M8 2c1.8 2 2.6 3.9 2.6 6S9.8 12 8 14c-1.8-2-2.6-3.9-2.6-6S6.2 4 8 2z" />
        </svg>
      )
    default:
      return (
        <svg {...common}>
          <path d="M1.8 8.5h3l1.5-4 2.4 8 1.7-5.5h2.8" />
        </svg>
      )
  }
}

function splitSize(text: string): [string, string] {
  const index = text.lastIndexOf(' ')
  if (index < 0) return [text, '']
  return [text.slice(0, index), text.slice(index + 1)]
}

function bootDate(uptimeSeconds: number): string {
  const boot = new Date(Date.now() - uptimeSeconds * 1000)
  return `${boot.getMonth() + 1}月${boot.getDate()}日开机`
}

export function StatusScreen({ active }: StatusScreenProps): JSX.Element {
  const [snapshot, setSnapshot] = useState<StatusSnapshot | null>(null)
  const [hardware, setHardware] = useState<HardwareExtra | null>(null)
  const [gpuUsage, setGpuUsage] = useState<number | null>(null)
  const [gpuSupported, setGpuSupported] = useState<boolean | null>(null)
  const [gpuHistory, setGpuHistory] = useState<number[]>([])
  const [diskHistory, setDiskHistory] = useState<number[]>([])
  const [icons, setIcons] = useState<Record<string, string | null>>({})
  const [error, setError] = useState<string | null>(null)
  const [killTarget, setKillTarget] = useState<{ pid: number; name: string } | null>(null)
  const [killing, setKilling] = useState(false)
  const hardwareLoaded = useRef(false)
  const iconsRef = useRef<Record<string, string | null>>({})
  const requested = useRef<Set<string>>(new Set())

  useEffect(() => {
    const offSnapshot = window.sweep.status.onSnapshot((next) => {
      setSnapshot(next)
      setError(null)
      setDiskHistory((history) => [
        ...history.slice(-59),
        (next.disk_io?.read_rate ?? 0) + (next.disk_io?.write_rate ?? 0)
      ])
    })
    const offGpu = window.sweep.status.onGpu((sample) => {
      if (sample.supported === false) {
        setGpuSupported(false)
        setGpuUsage(null)
        return
      }
      if (sample.supported === true) setGpuSupported(true)
      if (sample.usage == null) return
      setGpuUsage(sample.usage)
      setGpuHistory((history) => [...history.slice(-59), sample.usage ?? 0])
    })
    const offError = window.sweep.status.onError((message) => setError(message))
    return () => {
      offSnapshot()
      offGpu()
      offError()
    }
  }, [])

  useEffect(() => {
    if (!active) return
    void window.sweep.status.start().catch((reason) => setError(String(reason)))
    return () => {
      void window.sweep.status.stop().catch(() => undefined)
    }
  }, [active])

  useEffect(() => {
    if (!active || hardwareLoaded.current) return
    hardwareLoaded.current = true
    void window.sweep.status.hardware().then(setHardware).catch(() => undefined)
  }, [active])

  useEffect(() => {
    const procs = snapshot?.top_processes?.slice(0, 8) ?? []
    // Include the name so a reused pid is fetched again with its new icon.
    const keyOf = (proc: { pid: number; name: string }): string =>
      `${proc.pid}:${proc.name.toLowerCase()}`
    const missing = procs.filter((proc) => !requested.current.has(keyOf(proc)))
    if (missing.length === 0) return
    const keys = missing.map(keyOf)
    keys.forEach((key) => requested.current.add(key))
    // Snapshot updates every second; they must not cancel an icon request.
    // A failed request releases its keys so a later snapshot retries them.
    void window.sweep.status
      .processIcons(missing.map((proc) => ({ pid: proc.pid, name: proc.name })))
      .then((result) => {
        iconsRef.current = { ...iconsRef.current, ...result }
        setIcons(iconsRef.current)
      })
      .catch(() => {
        keys.forEach((key) => requested.current.delete(key))
      })
  }, [snapshot])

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

  const memory = snapshot?.memory
  const usedPercent = memory?.used_percent ?? 0
  const diskFree = primaryDisk ? Math.max(0, primaryDisk.total - primaryDisk.used) : 0
  const netRx = primaryNetwork?.rx_rate_mbs ?? 0
  const netTx = primaryNetwork?.tx_rate_mbs ?? 0
  const readRate = snapshot?.disk_io?.read_rate ?? 0
  const writeRate = snapshot?.disk_io?.write_rate ?? 0
  const ioRate = readRate + writeRate
  const gpuValue = gpuUsage ?? hardware?.gpuUsage ?? 0
  const gpuKnown = gpuUsage != null || hardware?.gpuUsage != null
  const gpuUnsupported = gpuSupported === false
  const gpuName = hardware?.gpuName ?? 'GPU'
  const cpuClock = hardware?.cpuClockGHz ? `${Number(hardware.cpuClockGHz.toFixed(2))} GHz` : ''
  const battery = snapshot?.batteries?.[0] ?? null
  const healthMessage = !snapshot
    ? '等待状态采集…'
    : snapshot.health_score >= 90
      ? '当前指标正常'
      : snapshot.health_score >= 75
        ? '整体状态良好'
        : snapshot.health_score >= 60
          ? '有几项指标需要留意'
          : '建议立即处理系统问题'
  const [freeValue, freeUnit] = splitSize(formatBytes(diskFree))
  const [netValue, netUnit] = splitSize(formatRate(netRx))
  const [ioValue, ioUnit] = splitSize(formatRate(ioRate))
  const hostBadge = snapshot
    ? [
        shortCpuModel(hardware?.cpuName ?? snapshot.hardware?.cpu_model),
        snapshot.hardware?.total_ram,
        snapshot.hardware?.os_version
      ]
        .filter(Boolean)
        .join('  ')
    : ''

  const rxHistory = snapshot?.network_history?.rx_history?.slice(-48) ?? []
  const txHistory = snapshot?.network_history?.tx_history?.slice(-48) ?? []
  const netHistory = rxHistory.length > 0 ? rxHistory : [0, netRx]
  const upHistory = txHistory.length > 0 ? txHistory : [0, netTx]
  const cores = snapshot?.cpu?.per_core ?? []
  const diskSmart = primaryDisk ? smartLabel(primaryDisk.smart_status) : ''
  const topProcs = snapshot?.top_processes?.slice(0, 8) ?? []
  const loadLabel = (percent: number): string =>
    percent >= 70 ? '高负载' : percent >= 35 ? '中等负载' : '低负载'

  const kill = async (): Promise<void> => {
    if (!killTarget) return
    setKilling(true)
    try {
      const result = await window.sweep.status.kill(killTarget.pid)
      toast(result.ok ? `已结束 ${killTarget.name}` : result.message ?? '无法结束进程')
    } catch {
      toast('无法结束进程')
    } finally {
      setKilling(false)
      setKillTarget(null)
    }
  }

  if (error && !snapshot) {
    const samplingOff = error.includes('采样已关闭')
    return (
      <div className="status-screen">
        <div className="status-error">
          {samplingOff ? (
            '状态采样已关闭，可在“设置 → 常规”中重新开启。'
          ) : (
            <>
              无法读取状态数据：{error}
              <br />
              请确认 resources/mole-cli 中包含 bin/status.exe，或重新运行 npm run dev。
            </>
          )}
        </div>
      </div>
    )
  }

  return (
    <div className="status-screen">
      {error ? <div className="status-warning">状态采样中断：{error}</div> : null}
      <div className="status-grid">
        <div className="card health-card">
          <div className="card-head">
            <CardIcon kind="health" />
            健康度
            <span className="badge">{hostBadge || '正在读取硬件信息'}</span>
          </div>
          <div className="card-value">
            {snapshot ? Math.round(snapshot.health_score) : '—'}
            <span className="health-label">{snapshot ? healthLabel(snapshot.health_score) : ''}</span>
          </div>
          <div className="health-msg" title={snapshot?.health_score_msg || ''}>
            {healthMessage}
          </div>
          {snapshot ? (
            <div className="health-uptime">
              已运行 {formatUptime(snapshot.uptime_seconds)}
              {snapshot.uptime_seconds ? ` · ${bootDate(snapshot.uptime_seconds)}` : ''}
            </div>
          ) : null}
          <img className="sun" src="planets/sun.webp" alt="" draggable={false} />
        </div>

        <div className="card">
          <div className="card-head">
            <CardIcon kind="cpu" />
            CPU
            <span className="badge">{cpuClock || '处理器'}</span>
          </div>
          <div className="card-value">
            {snapshot ? formatPercent(snapshot.cpu.usage) : '—'}
            <span className="unit">%</span>
          </div>
          <div className="card-visual">
            <CoreBars cores={cores.length > 0 ? cores : [snapshot?.cpu.usage ?? 0]} />
          </div>
          <div
            className="card-foot"
            title={snapshot?.cpu.per_core_estimated ? '系统未提供完整单核数据，单核占用为估算值。' : undefined}
          >
            {snapshot
              ? `${loadLabel(snapshot.cpu.usage)} · ${snapshot.cpu.core_count} 核${
                  snapshot.cpu.per_core_estimated ? ' · 单核占用为估算' : ''
                }`
              : '等待采集…'}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <CardIcon kind="gpu" />
            GPU
            <span className="badge">{gpuName}</span>
          </div>
          <div className="card-value">
            {gpuUnsupported || !gpuKnown ? '—' : formatPercent(gpuValue)}
            {!gpuUnsupported && gpuKnown ? <span className="unit">%</span> : null}
          </div>
          <div className="card-visual">
            {gpuKnown ? (
              <Sparkline
                data={gpuHistory.length > 1 ? gpuHistory : [0, gpuValue]}
                color="#d8c47a"
                fill={false}
                height={40}
              />
            ) : null}
          </div>
          <div className="card-foot">
            {gpuUnsupported
              ? '未检测到受支持的 GPU'
              : !gpuKnown
                ? '等待 GPU 数据…'
                : hardware?.gpuMemoryTotalMB
                  ? `${loadLabel(gpuValue)} · 显存 ${Math.round(
                      (hardware.gpuMemoryUsedMB ?? 0) / 1024
                    )} / ${Math.round(hardware.gpuMemoryTotalMB / 1024)} GB`
                  : `${loadLabel(gpuValue)} · ${gpuName}`}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <CardIcon kind="memory" />
            内存
            <span className="badge">{memory ? pressureLabel(usedPercent) : '—'}</span>
          </div>
          <div className="card-value">
            {memory ? formatPercent(usedPercent) : '—'}
            <span className="unit">%</span>
          </div>
          <div className="card-visual">
            <MiniBar percent={usedPercent} tone="gold" />
          </div>
          <div className="card-foot">
            {memory
              ? `${formatGB(memory.used)} / ${formatGB(memory.total)} · 页面文件 ${formatGB(memory.swap_used)}`
              : '等待采集…'}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <CardIcon kind="battery" />
            电池
            <span className="badge">
              {battery ? `健康 ${battery.health || '—'}` : '未检测'}
            </span>
          </div>
          <div className="card-value">
            {battery ? formatPercent(battery.percent) : '—'}
            {battery ? <span className="unit">%</span> : null}
          </div>
          <div className="card-visual">
            {battery ? <MiniBar percent={battery.percent} tone="green" /> : null}
          </div>
          <div className="card-foot">
            {battery
              ? `${battery.status || '状态未知'}${battery.time_left ? ` · 剩余 ${battery.time_left}` : ''} · 循环 ${battery.cycle_count} 次`
              : '此设备未检测到电池'}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <CardIcon kind="disk" />
            可用空间
            <span className="badge">{primaryDisk ? formatBytes(primaryDisk.total) : '—'}</span>
          </div>
          <div className="card-value">
            {primaryDisk ? freeValue : '—'}
            <span className="unit">{freeUnit}</span>
          </div>
          <div className="card-visual">
            <MiniBar percent={primaryDisk?.used_percent ?? 0} tone="blue" />
          </div>
          <div className="card-foot">
            {primaryDisk
              ? `已用 ${formatBytes(primaryDisk.used)} · ${Math.round(primaryDisk.used_percent)}%${
                  diskSmart ? ` · ${diskSmart}` : ''
                }`
              : '等待采集…'}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <CardIcon kind="network" />
            网络
            <span className="badge">{primaryNetwork?.name ?? '—'}</span>
          </div>
          <div className="card-value">
            {netValue}
            <span className="unit">{netUnit}</span>
          </div>
          <div className="card-visual">
            <Sparkline
              data={netHistory}
              color="#7fb7a6"
              height={40}
              className="chart-net"
              maxValue={Math.max(...netHistory, ...upHistory, 0.05)}
            />
          </div>
          <div className="card-foot">
            上传 {formatRate(netTx)} · {primaryNetwork?.ip ?? '无地址'}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <CardIcon kind="activity" />
            磁盘活动
            <span className="badge">{primaryDisk?.mount ?? 'I/O'}</span>
          </div>
          <div className="card-value">
            {ioValue}
            <span className="unit">{ioUnit}</span>
          </div>
          <div className="card-visual">
            <Sparkline
              data={diskHistory.length > 1 ? diskHistory : [0, ioRate]}
              color="#7f9fd0"
              fill={false}
              height={40}
              maxValue={Math.max(...diskHistory, 0.05)}
            />
          </div>
          <div className="card-foot">
            读取 {formatRate(readRate)} · 写入 {formatRate(writeRate)}
          </div>
        </div>

        <div className="card process-card">
          <div className="process-head">
            <CardIcon kind="activity" />
            高占用进程
            <span style={{ marginLeft: 'auto', color: 'rgba(255,255,255,0.4)' }}>按内存排序</span>
          </div>
          <table className="ptable">
            <thead>
              <tr>
                <th>名称 ({topProcs.length})</th>
                <th>内存</th>
                <th>% CPU</th>
                <th>PID</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {topProcs.map((proc) => (
                <tr key={`${proc.pid}-${proc.name}`}>
                  <td>
                    <div className="proc-name">
                      {icons[proc.pid] ? (
                        <img className="proc-icon" src={icons[proc.pid] as string} alt="" draggable={false} />
                      ) : (
                        <span className="proc-icon letter">{proc.name.slice(0, 1).toUpperCase()}</span>
                      )}
                      <span>{proc.name}</span>
                    </div>
                  </td>
                  <td>{proc.memory_bytes ? formatBytes(proc.memory_bytes) : `${formatPercent(proc.memory)}%`}</td>
                  <td>
                    <span className="cpu-track">
                      <i style={{ width: `${Math.min(100, proc.cpu)}%` }} />
                    </span>
                    {formatPercent(proc.cpu)}
                  </td>
                  <td>{proc.pid}</td>
                  <td>
                    <button
                      className="proc-more"
                      title="结束进程"
                      onClick={() => setKillTarget({ pid: proc.pid, name: proc.name })}
                    >
                      <svg width="13" height="13" viewBox="0 0 16 16" fill="currentColor">
                        <circle cx="3" cy="8" r="1.1" />
                        <circle cx="8" cy="8" r="1.1" />
                        <circle cx="13" cy="8" r="1.1" />
                      </svg>
                    </button>
                  </td>
                </tr>
              ))}
              {topProcs.length === 0 ? (
                <tr>
                  <td colSpan={5} style={{ textAlign: 'center', color: 'rgba(255,255,255,0.4)', padding: 22 }}>
                    正在采集进程信息…
                  </td>
                </tr>
              ) : null}
            </tbody>
          </table>
        </div>
      </div>

      {killTarget ? (
        <Modal
          title="结束进程"
          desc="强制结束进程可能导致未保存的数据丢失，请确认后继续。"
          onClose={() => {
            if (!killing) setKillTarget(null)
          }}
          footer={
            <>
              <span className="sheet-note">
                {killTarget.name} · PID {killTarget.pid}
              </span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setKillTarget(null)} disabled={killing}>
                  取消
                </button>
                <button className="btn-primary" onClick={() => void kill()} disabled={killing}>
                  {killing ? '正在结束…' : '结束进程'}
                </button>
              </div>
            </>
          }
        >
          <div className="clean-item">
            <span className="clean-item-name">{killTarget.name}</span>
            <span className="clean-item-size">PID {killTarget.pid}</span>
          </div>
        </Modal>
      ) : null}
    </div>
  )
}
