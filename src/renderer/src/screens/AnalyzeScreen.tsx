import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent } from 'react'
import type { AnalyzeEntry, AnalyzeResult } from '@shared/types'
import { Modal } from '../components/Modal'
import { Planet } from '../components/Planet'
import { FolderGlyph, Treemap } from '../components/Treemap'
import { formatBytes } from '../lib/format'
import { toast } from '../lib/toast'

interface AnalyzeScreenProps {
  active: boolean
}

interface MenuState {
  entry: AnalyzeEntry
  x: number
  y: number
}

function sortEntries(entries: AnalyzeEntry[]): AnalyzeEntry[] {
  return entries.slice().sort((a, b) => b.size - a.size)
}

export function AnalyzeScreen({ active }: AnalyzeScreenProps): JSX.Element {
  const [stack, setStack] = useState<string[]>([''])
  const [result, setResult] = useState<AnalyzeResult | null>(null)
  const [loading, setLoading] = useState(false)
  const [selectedPath, setSelectedPath] = useState<string | null>(null)
  const [menu, setMenu] = useState<MenuState | null>(null)
  const [confirmEntry, setConfirmEntry] = useState<AnalyzeEntry | null>(null)
  const [trashing, setTrashing] = useState(false)
  const [diskInfo, setDiskInfo] = useState<{ total: number; free: number; used: number } | null>(
    null
  )
  const started = useRef(false)

  const current = stack[stack.length - 1] ?? ''

  const scan = useCallback(async (path: string): Promise<void> => {
    setLoading(true)
    setSelectedPath(null)
    setMenu(null)
    try {
      const next = await window.sweep.analyze.scan(path || undefined)
      setResult(next)
    } catch {
      toast('分析失败，请检查 Mole CLI 与目录权限')
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    if (active && !started.current) {
      started.current = true
      void scan('')
    }
  }, [active, scan])

  useEffect(() => {
    if (!active) return
    const drive = /^[A-Za-z]:/.test(current) ? `${current.slice(0, 2)}\\` : 'C:\\'
    let cancelled = false
    void window.sweep.analyze
      .disk(drive)
      .then((next) => {
        if (!cancelled) setDiskInfo(next)
      })
      .catch(() => undefined)
    return () => {
      cancelled = true
    }
  }, [active, current])

  useEffect(() => {
    if (!menu) return
    const close = (): void => setMenu(null)
    window.addEventListener('mousedown', close)
    window.addEventListener('blur', close)
    return () => {
      window.removeEventListener('mousedown', close)
      window.removeEventListener('blur', close)
    }
  }, [menu])

  const entries = useMemo(() => sortEntries(result?.entries ?? []), [result])
  const totalSize = useMemo(
    () =>
      result?.total_size && result.total_size > 0
        ? result.total_size
        : entries.reduce((sum, entry) => sum + entry.size, 0),
    [entries, result]
  )

  const crumbs = useMemo(() => {
    if (!current) return []
    const parts = current.split(/[\\/]+/).filter(Boolean)
    const items: Array<{ label: string; path: string }> = []
    let prefix = ''
    for (const part of parts) {
      if (/^[A-Za-z]:$/.test(part)) {
        prefix = `${part}\\`
        items.push({ label: part, path: prefix })
      } else {
        prefix = prefix ? `${prefix.replace(/[\\/]+$/, '')}\\${part}` : part
        items.push({ label: part, path: prefix })
      }
    }
    return items
  }, [current])

  const goTo = (path: string): void => {
    setStack((previous) => {
      const index = previous.indexOf(path)
      if (index >= 0) return previous.slice(0, index + 1)
      return [...previous, path]
    })
    void scan(path)
  }

  const enter = (entry: AnalyzeEntry): void => {
    if (!entry.is_dir) {
      void window.sweep.analyze.open(entry.path)
      return
    }
    setStack((previous) => [...previous, entry.path])
    void scan(entry.path)
  }

  const openMenu = (entry: AnalyzeEntry, event: MouseEvent): void => {
    const x = Math.min(event.clientX, window.innerWidth - 212)
    const y = Math.min(event.clientY, window.innerHeight - 190)
    setSelectedPath(entry.path)
    setMenu({ entry, x, y })
  }

  const trash = async (): Promise<void> => {
    if (!confirmEntry) return
    setTrashing(true)
    try {
      const results = await window.sweep.analyze.trash([confirmEntry.path])
      const failed = results.find((item) => !item.ok)
      if (failed) toast(failed.error ?? '无法移到回收站')
      else toast(`已移到回收站：${confirmEntry.name}`)
    } catch {
      toast('无法移到回收站')
    } finally {
      setTrashing(false)
      setConfirmEntry(null)
      void scan(current)
    }
  }

  return (
    <div className="analyze-screen">
      <aside className="an-side">
        <Planet name="jupiter" size={104} className="an-planet" />
        <div className="an-meta">
          {entries.length} 项 · {formatBytes(totalSize)}
        </div>
        <div className="an-cap">当前目录</div>
        <div className="an-list">
          {entries.map((entry) => (
            <div
              key={entry.path}
              className={`an-row ${entry.path === selectedPath ? 'selected' : ''}`}
              onClick={() => setSelectedPath(entry.path)}
              onDoubleClick={() => enter(entry)}
            >
              <span className="folder-icon">
                <FolderGlyph size={17} />
              </span>
              <div style={{ minWidth: 0 }}>
                <div className="an-row-name">{entry.name}</div>
                <div className="an-row-size">{formatBytes(entry.size)}</div>
              </div>
              <button
                className="chev"
                title="进入"
                onClick={(event) => {
                  event.stopPropagation()
                  enter(entry)
                }}
              >
                <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round">
                  <path d="M4.5 2.5L8 6l-3.5 3.5" />
                </svg>
              </button>
            </div>
          ))}
          {entries.length === 0 && !loading ? (
            <div className="an-hint">这个目录是空的，或没有可读取的子项。</div>
          ) : null}
        </div>
        <div className="an-hint">右键可打开或移到回收站</div>
      </aside>

      <section className="an-main">
        <div className="an-topbar">
          <div className="crumbs">
            <button className={current ? 'crumb' : 'crumb current'} onClick={() => goTo('')}>
              整个磁盘
            </button>
            {crumbs.map((crumb) => (
              <span key={crumb.path} style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
                <span className="crumb-sep">›</span>
                <button
                  className={crumb.path === current ? 'crumb current' : 'crumb'}
                  onClick={() => goTo(crumb.path)}
                >
                  {crumb.label}
                </button>
              </span>
            ))}
          </div>
          <div className="an-stats">
            {loading ? (
              <>
                <span className="spinner" />
                <span>扫描中…</span>
              </>
            ) : (
              <>
                <div className="minibar">
                  <i
                    style={{
                      width: diskInfo
                        ? `${Math.min(100, Math.round((diskInfo.used / Math.max(1, diskInfo.total)) * 100))}%`
                        : '0%'
                    }}
                  />
                </div>
                <span>
                  文件 {formatBytes(totalSize)}
                  {diskInfo
                    ? ` · 已用 ${formatBytes(diskInfo.used)} / ${formatBytes(diskInfo.total)}`
                    : ` · ${entries.length} 项`}
                </span>
              </>
            )}
            <button
              className={`icon-btn ${loading ? 'spinning' : ''}`}
              style={{ width: 26, height: 26 }}
              onClick={() => void scan(current)}
              title="重新扫描"
            >
              <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round">
                <path d="M13.4 6.6A5.6 5.6 0 1 0 13.6 9" />
                <path d="M13.7 2.8v4h-4" />
              </svg>
            </button>
          </div>
        </div>

        <Treemap
          entries={entries}
          selected={selectedPath}
          loading={loading}
          onSelect={(entry) => setSelectedPath(entry.path)}
          onOpen={enter}
          onContext={openMenu}
        />
      </section>

      {menu ? (
        <div
          className="context-menu"
          style={{ left: menu.x, top: menu.y }}
          onMouseDown={(event) => event.stopPropagation()}
        >
          <button
            onClick={() => {
              enter(menu.entry)
              setMenu(null)
            }}
          >
            {menu.entry.is_dir ? '打开目录' : '打开文件'}
          </button>
          <button
            onClick={() => {
              void window.sweep.analyze.reveal(menu.entry.path)
              setMenu(null)
            }}
          >
            在资源管理器中显示
          </button>
          <button
            onClick={() => {
              void scan(current)
              setMenu(null)
            }}
          >
            重新扫描
          </button>
          <div className="sep" />
          <button
            className="danger"
            onClick={() => {
              setConfirmEntry(menu.entry)
              setMenu(null)
            }}
          >
            移到回收站
          </button>
        </div>
      ) : null}

      {confirmEntry ? (
        <Modal
          title="移到回收站"
          desc="项目会先进入回收站，可从回收站还原。受系统保护的路径会被自动跳过。"
          onClose={() => {
            if (!trashing) setConfirmEntry(null)
          }}
          footer={
            <>
              <span className="sheet-note">{formatBytes(confirmEntry.size)}</span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setConfirmEntry(null)} disabled={trashing}>
                  取消
                </button>
                <button className="btn-primary" onClick={() => void trash()} disabled={trashing}>
                  {trashing ? '正在移动…' : '移到回收站'}
                </button>
              </div>
            </>
          }
        >
          <div className="clean-item">
            <span className="clean-item-name" title={confirmEntry.path}>
              {confirmEntry.path}
            </span>
            <span className="clean-item-size">{formatBytes(confirmEntry.size)}</span>
          </div>
        </Modal>
      ) : null}
    </div>
  )
}
