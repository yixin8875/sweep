import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent } from 'react'
import type { AnalyzeEntry, AnalyzeResult } from '@shared/types'
import { Modal } from '../components/Modal'
import { Planet } from '../components/Planet'
import { FolderGlyph, Treemap } from '../components/Treemap'
import { formatBytes } from '../lib/format'
import { buildCrumbs, parentPath, type Platform } from '../lib/path'
import { toast } from '../lib/toast'

interface AnalyzeScreenProps {
  active: boolean
}

interface MenuState {
  entry: AnalyzeEntry
  x: number
  y: number
}

interface LargeFile {
  name: string
  path: string
  size: number
}

type View = 'dir' | 'large'
type SortKey = 'size' | 'name'

function sortEntries(entries: AnalyzeEntry[]): AnalyzeEntry[] {
  return entries.slice().sort((a, b) => b.size - a.size)
}

function pluralReasons(reasons: string[]): string {
  return reasons.slice(0, 2).join('；')
}

export function AnalyzeScreen({ active }: AnalyzeScreenProps): JSX.Element {
  const [platform, setPlatform] = useState<Platform | null>(null)
  const [stack, setStack] = useState<string[]>([''])
  const [result, setResult] = useState<AnalyzeResult | null>(null)
  const [loading, setLoading] = useState(false)
  const [view, setView] = useState<View>('dir')
  const [query, setQuery] = useState('')
  const [sortKey, setSortKey] = useState<SortKey>('size')
  const [selectedPath, setSelectedPath] = useState<string | null>(null)
  const [selected, setSelected] = useState<Set<string>>(() => new Set())
  const [menu, setMenu] = useState<MenuState | null>(null)
  const [confirmEntries, setConfirmEntries] = useState<AnalyzeEntry[] | null>(null)
  const [trashing, setTrashing] = useState(false)
  const [diskInfo, setDiskInfo] = useState<{ total: number; free: number; used: number } | null>(
    null
  )
  const [scanError, setScanError] = useState<string | null>(null)
  const scanSeq = useRef(0)
  const started = useRef(false)

  const current = stack[stack.length - 1] ?? ''

  useEffect(() => {
    let cancelled = false
    void window.sweep.app
      .platform()
      .then((value) => {
        if (!cancelled) setPlatform(value)
      })
      .catch(() => {
        if (!cancelled) setPlatform('windows')
      })
    return () => {
      cancelled = true
    }
  }, [])

  const scan = useCallback(async (path: string): Promise<void> => {
    const id = scanSeq.current + 1
    scanSeq.current = id
    setLoading(true)
    setSelectedPath(null)
    setSelected(new Set())
    setMenu(null)
    setResult(null)
    setScanError(null)
    try {
      const next = await window.sweep.analyze.scan(path || undefined, id)
      if (scanSeq.current !== id) return
      if (next.scanId != null && next.scanId !== id) return
      setResult(next)
    } catch (error) {
      if (scanSeq.current !== id) return
      setResult(null)
      const message = String(error)
      if (!message.includes('已取消')) {
        setScanError(message)
        toast(`分析失败：${message}`)
      }
    } finally {
      if (scanSeq.current === id) setLoading(false)
    }
  }, [])

  useEffect(() => {
    if (active && !started.current) {
      started.current = true
      void scan('')
    }
  }, [active, scan])

  useEffect(() => {
    if (!active || !platform) return
    const drive =
      platform === 'windows'
        ? /^[A-Za-z]:/.test(current)
          ? `${current.slice(0, 2)}\\`
          : 'C:\\'
        : '/'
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
  }, [active, current, platform])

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

  const goTo = useCallback(
    (path: string): void => {
      setStack((previous) => {
        const index = previous.indexOf(path)
        if (index >= 0) return previous.slice(0, index + 1)
        return [...previous, path]
      })
      setQuery('')
      void scan(path)
    },
    [scan]
  )

  const back = useCallback((): void => {
    if (!platform || !current) return
    goTo(parentPath(current, platform))
  }, [current, goTo, platform])

  const cancelScan = async (): Promise<void> => {
    scanSeq.current += 1
    try {
      await window.sweep.analyze.cancel()
    } catch (error) {
      toast(String(error) || '无法停止扫描')
    }
    setLoading(false)
    setResult(null)
    toast('已停止扫描')
  }

  useEffect(() => {
    if (!active) return
    const onKey = (event: KeyboardEvent): void => {
      const target = event.target as HTMLElement | null
      const typing =
        target != null &&
        (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)
      if (event.altKey && event.key === 'ArrowLeft') {
        event.preventDefault()
        back()
      } else if (event.key === 'Backspace' && !typing) {
        event.preventDefault()
        back()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [active, back])

  const entries = useMemo(() => sortEntries(result?.entries ?? []), [result])
  const largeFiles = useMemo<LargeFile[]>(
    () => (result?.large_files ?? []).slice().sort((a, b) => b.size - a.size),
    [result]
  )

  const totalSize = useMemo(
    () =>
      result?.total_size && result.total_size > 0
        ? result.total_size
        : entries.reduce((sum, entry) => sum + entry.size, 0),
    [entries, result]
  )

  const visibleEntries = useMemo(() => {
    const needle = query.trim().toLowerCase()
    const filtered = needle
      ? entries.filter((entry) => entry.name.toLowerCase().includes(needle))
      : entries
    if (sortKey === 'name') {
      return filtered.slice().sort((a, b) => a.name.localeCompare(b.name, 'zh-CN'))
    }
    return filtered
  }, [entries, query, sortKey])

  const visibleLargeFiles = useMemo(() => {
    const needle = query.trim().toLowerCase()
    const filtered = needle
      ? largeFiles.filter(
          (file) =>
            file.name.toLowerCase().includes(needle) ||
            file.path.toLowerCase().includes(needle)
        )
      : largeFiles
    if (sortKey === 'name') {
      return filtered.slice().sort((a, b) => a.name.localeCompare(b.name, 'zh-CN'))
    }
    return filtered
  }, [largeFiles, query, sortKey])

  const selectedFiles = useMemo(
    () => largeFiles.filter((file) => selected.has(file.path)),
    [largeFiles, selected]
  )
  const selectedBytes = useMemo(
    () => selectedFiles.reduce((sum, file) => sum + file.size, 0),
    [selectedFiles]
  )

  const scanWarning = useMemo(() => {
    const status = result?.scan_status?.trim()
    if (!status) return null
    const normalized = status.toLowerCase()
    if (['ok', 'complete', 'completed', 'success', 'done', 'ready'].includes(normalized)) {
      return null
    }
    return status
  }, [result])

  const crumbs = useMemo(
    () => (platform ? buildCrumbs(current, platform) : []),
    [current, platform]
  )

  const enter = (entry: AnalyzeEntry): void => {
    if (!entry.is_dir) {
      void window.sweep.analyze
        .open(entry.path)
        .catch((error) => toast(String(error) || '无法打开文件'))
      return
    }
    setStack((previous) => [...previous, entry.path])
    setQuery('')
    void scan(entry.path)
  }

  const openMenu = (entry: AnalyzeEntry, event: MouseEvent): void => {
    const x = Math.min(event.clientX, window.innerWidth - 212)
    const y = Math.min(event.clientY, window.innerHeight - 190)
    setSelectedPath(entry.path)
    setMenu({ entry, x, y })
  }

  const toggleSelect = (path: string): void => {
    setSelected((previous) => {
      const copy = new Set(previous)
      if (copy.has(path)) copy.delete(path)
      else copy.add(path)
      return copy
    })
  }

  const trash = async (): Promise<void> => {
    const targets = confirmEntries ?? []
    if (targets.length === 0) return
    setTrashing(true)
    try {
      const results = await window.sweep.analyze.trash(targets.map((entry) => entry.path))
      const failed = results.filter((item) => !item.ok)
      if (failed.length === 0) {
        toast(`已移到回收站：${targets.length} 项`)
      } else {
        toast(
          `${targets.length - failed.length} 项已移到回收站，${failed.length} 项失败：${pluralReasons(
            failed.map((item) => item.error ?? item.path)
          )}`
        )
      }
    } catch {
      toast('无法移到回收站')
    } finally {
      setTrashing(false)
      setConfirmEntries(null)
      setSelected(new Set())
      void scan(current)
    }
  }

  const confirmBytes = (confirmEntries ?? []).reduce((sum, entry) => sum + entry.size, 0)
  const rootLabel = platform === 'windows' ? '整个磁盘' : '根目录'

  return (
    <div className="analyze-screen">
      <aside className="an-side">
        <Planet name="jupiter" size={104} className="an-planet" />
        <div className="an-meta">
          {entries.length} 项 · {formatBytes(totalSize)}
        </div>
        <div className="an-cap">当前目录</div>
        <div className="an-list">
          {visibleEntries.map((entry) => (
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
          {visibleEntries.length === 0 && !loading ? (
            <div className="an-hint">
              {scanError ??
                (query ? '没有匹配的项目。' : '这个目录是空的，或没有可读取的子项。')}
            </div>
          ) : null}
        </div>
        <div className="an-hint">右键可打开或移到回收站 · Alt+← 返回上级</div>
      </aside>

      <section className="an-main">
        <div className="an-topbar">
          <button
            className="icon-btn"
            style={{ width: 26, height: 26 }}
            onClick={back}
            disabled={!current}
            title="返回上一级"
          >
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
              <path d="M10 3L5 8l5 5" />
            </svg>
          </button>
          <div className="crumbs">
            <button className={current ? 'crumb' : 'crumb current'} onClick={() => goTo('')}>
              {rootLabel}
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
            {scanWarning ? <span className="an-warn">扫描状态：{scanWarning}</span> : null}
            {loading ? (
              <>
                <span className="spinner" />
                <span>扫描中…</span>
                <button className="linkbtn" onClick={() => void cancelScan()}>
                  停止
                </button>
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
                <button
                  className="icon-btn"
                  style={{ width: 26, height: 26 }}
                  onClick={() => void scan(current)}
                  title="重新扫描"
                >
                  <svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round">
                    <path d="M13.4 6.6A5.6 5.6 0 1 0 13.6 9" />
                    <path d="M13.7 2.8v4h-4" />
                  </svg>
                </button>
              </>
            )}
          </div>
        </div>

        <div className="an-tools">
          <div className="segmented">
            <button className={view === 'dir' ? 'active' : ''} onClick={() => setView('dir')}>
              目录
            </button>
            <button className={view === 'large' ? 'active' : ''} onClick={() => setView('large')}>
              大文件 {largeFiles.length}
            </button>
          </div>
          <div className="search-wrap">
            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4">
              <circle cx="7" cy="7" r="4.4" />
              <path d="M10.4 10.4L14 14" />
            </svg>
            <input
              value={query}
              placeholder={view === 'large' ? '筛选大文件' : '筛选当前目录'}
              onChange={(event) => setQuery(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Escape') setQuery('')
              }}
            />
          </div>
          <span style={{ flex: 1 }} />
          <button
            className={`sort-option ${sortKey === 'size' ? 'active' : ''}`}
            onClick={() => setSortKey('size')}
          >
            大小{sortKey === 'size' ? ' ↓' : ''}
          </button>
          <button
            className={`sort-option ${sortKey === 'name' ? 'active' : ''}`}
            onClick={() => setSortKey('name')}
          >
            名称
          </button>
        </div>

        {view === 'dir' ? (
          <Treemap
            entries={visibleEntries}
            selected={selectedPath}
            loading={loading}
            onSelect={(entry) => setSelectedPath(entry.path)}
            onOpen={enter}
            onContext={openMenu}
          />
        ) : (
          <div className="an-large">
            {visibleLargeFiles.length === 0 ? (
              <div className="empty-state">
                {loading ? (
                  <>
                    <span className="spinner" />
                    正在扫描大文件…
                  </>
                ) : (
                  scanError ?? '没有发现可列出的大文件'
                )}
              </div>
            ) : (
              visibleLargeFiles.map((file) => {
                const checked = selected.has(file.path)
                return (
                  <div
                    className={`an-row an-file ${checked ? 'selected' : ''}`}
                    key={file.path}
                    onClick={() => toggleSelect(file.path)}
                  >
                    <span className={`checkbox ${checked ? 'checked' : ''}`} aria-hidden="true">
                      {checked ? (
                        <svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                          <path d="M2.4 6.2l2.4 2.4 4.8-5" />
                        </svg>
                      ) : null}
                    </span>
                    <div style={{ minWidth: 0 }}>
                      <div className="an-row-name">{file.name}</div>
                      <div className="an-row-size" title={file.path}>
                        {file.path}
                      </div>
                    </div>
                    <span className="an-large-size">{formatBytes(file.size)}</span>
                  </div>
                )
              })
            )}
          </div>
        )}

        {selected.size > 0 ? (
          <div className="selection-bar" style={{ bottom: 18 }}>
            <span>
              已选择 <strong>{selected.size}</strong> 项 · {formatBytes(selectedBytes)}
            </span>
            <button
              className="btn-primary"
              onClick={() =>
                setConfirmEntries(
                  selectedFiles.map((file) => ({
                    name: file.name,
                    path: file.path,
                    size: file.size,
                    is_dir: false
                  }))
                )
              }
            >
              移到回收站
            </button>
          </div>
        ) : null}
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
              void window.sweep.analyze
                .reveal(menu.entry.path)
                .catch((error) => toast(String(error) || '无法在文件管理器中显示'))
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
              setConfirmEntries([menu.entry])
              setMenu(null)
            }}
          >
            移到回收站
          </button>
        </div>
      ) : null}

      {confirmEntries ? (
        <Modal
          title="移到回收站"
          desc="项目会先进入回收站，可从回收站还原。受系统保护的路径会被自动跳过。"
          onClose={() => {
            if (!trashing) setConfirmEntries(null)
          }}
          footer={
            <>
              <span className="sheet-note">
                {confirmEntries.length} 项 · {formatBytes(confirmBytes)}
              </span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setConfirmEntries(null)} disabled={trashing}>
                  取消
                </button>
                <button className="btn-primary" onClick={() => void trash()} disabled={trashing}>
                  {trashing ? '正在移动…' : '移到回收站'}
                </button>
              </div>
            </>
          }
        >
          {confirmEntries.slice(0, 40).map((entry) => (
            <div className="clean-item" key={entry.path}>
              <span className="clean-item-name" title={entry.path}>
                {entry.path}
              </span>
              <span className="clean-item-size">{formatBytes(entry.size)}</span>
            </div>
          ))}
          {confirmEntries.length > 40 ? (
            <div className="sheet-desc">另有 {confirmEntries.length - 40} 项未展开。</div>
          ) : null}
        </Modal>
      ) : null}
    </div>
  )
}
