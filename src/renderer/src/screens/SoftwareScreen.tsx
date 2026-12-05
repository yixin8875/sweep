import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { StartupItem, UninstallApp, UpdatesPayload } from '@shared/types'
import { Modal } from '../components/Modal'
import { formatBytes, formatGB } from '../lib/format'
import { toast } from '../lib/toast'

type Section = 'uninstall' | 'updates' | 'startups'
type SortKey = 'name' | 'size'

interface SoftwareScreenProps {
  active: boolean
}

function initial(name: string): string {
  return (name.trim()[0] || '?').toUpperCase()
}

export function SoftwareScreen({ active }: SoftwareScreenProps): JSX.Element {
  const [section, setSection] = useState<Section>('uninstall')
  const [apps, setApps] = useState<UninstallApp[]>([])
  const [icons, setIcons] = useState<Record<string, string | null>>({})
  const [loading, setLoading] = useState(false)
  const [loaded, setLoaded] = useState(false)
  const [sort, setSort] = useState<SortKey>('size')
  const [query, setQuery] = useState('')
  const [searchOpen, setSearchOpen] = useState(false)
  const [selected, setSelected] = useState<Set<string>>(() => new Set())
  const [confirming, setConfirming] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const [progress, setProgress] = useState({ done: 0, total: 0 })
  const [updates, setUpdates] = useState<UpdatesPayload | null>(null)
  const [startups, setStartups] = useState<StartupItem[] | null>(null)
  const [updatesLoading, setUpdatesLoading] = useState(false)
  const [startupsLoading, setStartupsLoading] = useState(false)
  const [updatesError, setUpdatesError] = useState<string | null>(null)
  const [startupsError, setStartupsError] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    return window.sweep.software.onIcon((id, icon) => {
      setIcons((current) => (current[id] === icon ? current : { ...current, [id]: icon }))
    })
  }, [])

  const loadApps = useCallback(async (force = false): Promise<void> => {
    setLoading(true)
    try {
      const list = await window.sweep.software.list(force)
      setApps(list)
      setLoaded(true)
    } catch {
      toast('无法读取已安装软件列表，请检查 Mole CLI')
    } finally {
      setLoading(false)
    }
  }, [])

  const loadUpdates = useCallback(async (): Promise<void> => {
    setUpdatesLoading(true)
    setUpdatesError(null)
    try {
      setUpdates(await window.sweep.software.updates())
    } catch (error) {
      toast('无法读取可用更新')
      setUpdatesError(String(error))
      setUpdates(null)
    } finally {
      setUpdatesLoading(false)
    }
  }, [])

  const loadStartups = useCallback(async (): Promise<void> => {
    setStartupsLoading(true)
    setStartupsError(false)
    try {
      const list = await window.sweep.software.startups()
      setStartups(list as unknown as StartupItem[])
    } catch {
      toast('无法读取开机启动项')
      setStartupsError(true)
      setStartups([])
    } finally {
      setStartupsLoading(false)
    }
  }, [])

  useEffect(() => {
    if (!active || loaded) return
    void loadApps()
  }, [active, loaded, loadApps])

  useEffect(() => {
    if (!active) return
    if (section === 'updates' && updates === null && !updatesLoading) void loadUpdates()
    if (section === 'startups' && startups === null && !startupsLoading) void loadStartups()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, section])

  useEffect(() => {
    if (searchOpen) inputRef.current?.focus()
  }, [searchOpen])

  const refresh = (): void => {
    if (section === 'uninstall') void loadApps(true)
    else if (section === 'updates') void loadUpdates()
    else void loadStartups()
  }

  const visible = useMemo(() => {
    const needle = query.trim().toLowerCase()
    const filtered = needle
      ? apps.filter(
          (app) =>
            app.name.toLowerCase().includes(needle) ||
            (app.publisher ?? '').toLowerCase().includes(needle)
        )
      : apps
    return filtered.slice().sort((a, b) => {
      if (sort === 'size') {
        const diff = (b.size_bytes ?? 0) - (a.size_bytes ?? 0)
        if (diff !== 0) return diff
      }
      return a.name.localeCompare(b.name, 'zh-CN')
    })
  }, [apps, query, sort])

  const installedBytes = useMemo(
    () => apps.reduce((sum, app) => sum + (app.size_bytes ?? 0), 0),
    [apps]
  )

  const selectedApps = useMemo(() => apps.filter((app) => selected.has(app.id)), [apps, selected])
  const selectedBytes = useMemo(
    () => selectedApps.reduce((sum, app) => sum + (app.size_bytes ?? 0), 0),
    [selectedApps]
  )

  const toggle = (id: string): void => {
    setSelected((current) => {
      const copy = new Set(current)
      if (copy.has(id)) copy.delete(id)
      else copy.add(id)
      return copy
    })
  }

  const runUninstall = async (): Promise<void> => {
    const targets = selectedApps
    if (targets.length === 0) return
    setUninstalling(true)
    setProgress({ done: 0, total: targets.length })
    let started = 0
    const failures: string[] = []
    for (let index = 0; index < targets.length; index += 1) {
      const app = targets[index]
      setProgress({ done: index, total: targets.length })
      if (app.unsupportedReason) {
        failures.push(`${app.name}：${app.unsupportedReason}`)
        continue
      }
      try {
        const result = await window.sweep.software.uninstall(app.id)
        if (result.ok) started += 1
        else failures.push(`${app.name}：${result.message ?? '未能启动卸载程序'}`)
      } catch (error) {
        failures.push(`${app.name}：${String(error)}`)
      }
    }
    setProgress({ done: targets.length, total: targets.length })
    setUninstalling(false)
    setConfirming(false)
    setSelected(new Set())
    if (failures.length > 0) {
      toast(
        `${started} 个已启动，${failures.length} 个未启动。${failures[0]}${
          failures.length > 1 ? ` 等 ${failures.length} 项` : ''
        }`
      )
    } else {
      toast(`已启动 ${started} 个应用的卸载程序，完成后刷新列表会更新已卸载统计`)
    }
    void loadApps(true)
  }

  const toggleStartup = async (item: StartupItem): Promise<void> => {
    const next = !item.enabled
    const patch = (enabledValue: boolean): void => {
      setStartups((current) =>
        current
          ? current.map((entry) =>
              entry.id === item.id
                ? { ...entry, enabled: enabledValue, source: enabledValue ? (entry.origin ?? entry.source) : 'disabled' }
                : entry
            )
          : current
      )
    }
    patch(next)
    try {
      const result = await window.sweep.software.toggleStartup(item as unknown as Record<string, unknown>, next)
      if (!result.ok) {
        patch(item.enabled)
        toast(result.message ?? '无法修改启动项')
      } else if (next) {
        // Reload so a restored item picks up its live id and hive.
        void loadStartups()
      }
    } catch {
      patch(item.enabled)
      toast('无法修改启动项')
    }
  }

  return (
    <div className="software-screen">
      <div className="toolbar">
        <div className="segmented">
          <button
            className={section === 'uninstall' ? 'active' : ''}
            onClick={() => setSection('uninstall')}
          >
            卸载
          </button>
          <button
            className={section === 'updates' ? 'active' : ''}
            onClick={() => setSection('updates')}
          >
            更新
          </button>
          <button
            className={section === 'startups' ? 'active' : ''}
            onClick={() => setSection('startups')}
          >
            启动项
          </button>
        </div>
        <button
          className={`icon-btn ${loading || updatesLoading || startupsLoading ? 'spinning' : ''}`}
          onClick={refresh}
          title="刷新"
        >
          <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round">
            <path d="M13.4 6.6A5.6 5.6 0 1 0 13.6 9" />
            <path d="M13.7 2.8v4h-4" />
          </svg>
        </button>

        <div className="toolbar-right">
          {section === 'uninstall' ? (
            <>
              <button
                className={`sort-option ${sort === 'name' ? 'active' : ''}`}
                onClick={() => setSort('name')}
              >
                名称
              </button>
              <button
                className={`sort-option ${sort === 'size' ? 'active' : ''}`}
                onClick={() => setSort('size')}
              >
                App 大小{sort === 'size' ? ' ↓' : ''}
              </button>
              <button
                className={`sort-option ${searchOpen ? 'active' : ''}`}
                onClick={() => setSearchOpen((open) => !open)}
              >
                筛选 =
              </button>
              {searchOpen ? (
                <div className="search-wrap">
                  <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4">
                    <circle cx="7" cy="7" r="4.4" />
                    <path d="M10.4 10.4L14 14" />
                  </svg>
                  <input
                    ref={inputRef}
                    value={query}
                    placeholder="搜索应用"
                    onChange={(event) => setQuery(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Escape') {
                        setQuery('')
                        setSearchOpen(false)
                      }
                    }}
                  />
                </div>
              ) : (
                <button className="sort-option" onClick={() => setSearchOpen(true)} title="搜索">
                  <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4">
                    <circle cx="7" cy="7" r="4.4" />
                    <path d="M10.4 10.4L14 14" />
                  </svg>
                </button>
              )}
            </>
          ) : null}
        </div>
      </div>

      {section === 'uninstall' ? (
        <>
          <div className="list-meta">
            已安装 App {apps.length} 个 · {formatBytes(installedBytes)}
            {selected.size > 0 ? ` · 已选择 ${selected.size} 个` : ''}
          </div>
          <div className="sw-list">
            {loading && apps.length === 0 ? (
              <div className="empty-state">
                <span className="spinner" />
                正在读取已安装软件…
              </div>
            ) : visible.length === 0 ? (
              <div className="empty-state">
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.2">
                  <rect x="3" y="5" width="18" height="14" rx="2.5" />
                  <path d="M3 9h18M8 13h3" />
                </svg>
                {apps.length === 0 ? '没有找到可卸载的应用' : '没有匹配的应用'}
              </div>
            ) : (
              visible.map((app) => {
                const checked = selected.has(app.id)
                return (
                  <div
                    className={`sw-row ${checked ? 'selected' : ''}`}
                    key={app.id}
                    onClick={() => toggle(app.id)}
                  >
                    <div className="sw-icon">
                      {icons[app.id] != null ? (
                        <img src={icons[app.id] as string} alt="" draggable={false} />
                      ) : (
                        <span className="letter">{initial(app.name)}</span>
                      )}
                    </div>
                    <div className="sw-main">
                      <div className="sw-name">
                        {app.name}
                        {app.unsupportedReason ? <span className="scope-chip">不支持</span> : null}
                      </div>
                      <div className="sw-sub">
                        {app.unsupportedReason ??
                          ([app.version, app.size].filter(Boolean).join(' · ') || app.source)}
                      </div>
                    </div>
                    <span className={`checkbox ${checked ? 'checked' : ''}`} aria-hidden="true">
                      {checked ? (
                        <svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                          <path d="M2.4 6.2l2.4 2.4 4.8-5" />
                        </svg>
                      ) : null}
                    </span>
                  </div>
                )
              })
            )}
          </div>
          {selected.size > 0 ? (
            <div className="selection-bar">
              <span>
                <strong>{selected.size}</strong> 个应用 · {formatBytes(selectedBytes)}
              </span>
              <button className="btn-primary" onClick={() => setConfirming(true)}>
                卸载
              </button>
            </div>
          ) : null}
        </>
      ) : null}

      {section === 'updates' ? (
        <>
          <div className="list-meta">
            {updatesLoading
              ? '正在检查可用更新…'
              : updates?.tool === 'missing'
                ? '未检测到更新工具'
                : updatesError || updates?.error
                  ? '检查更新失败'
                  : `${updates?.items.length ?? 0} 个可用更新`}
          </div>
          <div className="sw-list">
            {updatesLoading ? (
              <div className="empty-state">
                <span className="spinner" />
                正在通过 winget / Homebrew 检查更新…
              </div>
            ) : updates?.tool === 'missing' ? (
              <div className="empty-state">
                未检测到 winget 或 Homebrew
                <div className="sheet-desc">
                  安装更新工具后即可检查；当前不会把“检测失败”显示成“全部最新”。
                </div>
              </div>
            ) : updatesError || updates?.error ? (
              <div className="empty-state">
                无法检查可用更新
                <div className="sheet-desc">{updatesError ?? updates?.error}</div>
              </div>
            ) : updates && updates.items.length > 0 ? (
              updates.items.map((item) => (
                <div className="sw-row update" key={item.id}>
                  <div className="sw-icon">
                    <span className="letter">{initial(item.name)}</span>
                  </div>
                  <div className="sw-main">
                    <div className="sw-name">{item.name}</div>
                    <div className="sw-sub">
                      {item.current}
                      <span className="update-arrow">→</span>
                      {item.available}
                    </div>
                  </div>
                  <span className="update-badge">可更新</span>
                </div>
              ))
            ) : (
              <div className="empty-state">
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.2">
                  <path d="M12 3v11M7.5 9.5L12 14l4.5-4.5" />
                  <path d="M4 16.5V19a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2.5" />
                </svg>
                所有软件都是最新版本
              </div>
            )}
          </div>
          <div className="list-meta" style={{ marginTop: 0 }}>
            {updates?.tool === 'missing'
              ? '安装 winget（Windows）或 Homebrew（macOS）后可检查更新'
              : '当前版本仅支持检查更新；升级请使用 winget upgrade / brew upgrade'}
          </div>
        </>
      ) : null}

      {section === 'startups' ? (
        <>
          <div className="list-meta">
            {startupsLoading || startups === null
              ? '正在读取开机启动项…'
              : startupsError
                ? '无法读取开机启动项'
                : `${startups.filter((item) => item.enabled).length} 项已启用 · 共 ${startups.length} 项`}
          </div>
          <div className="sw-list">
            {startupsLoading || startups === null ? (
              <div className="empty-state">
                <span className="spinner" />
                正在读取注册表与启动文件夹…
              </div>
            ) : startupsError ? (
              <div className="empty-state">无法读取开机启动项</div>
            ) : startups.length > 0 ? (
              startups.map((item) => (
                <div className="startup-row" key={item.id}>
                  <div className="sw-icon" style={{ width: 34, height: 34 }}>
                    <span className="letter">{initial(item.name)}</span>
                  </div>
                  <div className="sw-main">
                    <div className="sw-name">
                      {item.name}
                      <span className="scope-chip">{item.scope === 'system' ? '系统' : '用户'}</span>
                      {item.needs_admin ? <span className="scope-chip">需管理员</span> : null}
                      {!item.enabled ? <span className="scope-chip">已禁用</span> : null}
                    </div>
                    <div className="startup-cmd">{item.command || '—'}</div>
                  </div>
                  <button
                    className={`switch ${item.enabled ? 'on' : ''}`}
                    onClick={() => void toggleStartup(item)}
                    title={
                      item.needs_admin && !item.enabled
                        ? '启用需要管理员权限'
                        : item.enabled
                          ? '禁用'
                          : '启用'
                    }
                  />
                </div>
              ))
            ) : (
              <div className="empty-state">没有读取到开机启动项</div>
            )}
          </div>
        </>
      ) : null}

      {confirming ? (
        <Modal
          title="卸载应用"
          desc="将依次调用各应用自带的卸载程序。部分程序会弹出自己的确认窗口，请按提示完成。"
          onClose={() => {
            if (!uninstalling) setConfirming(false)
          }}
          footer={
            <>
              <span className="sheet-note">
                {uninstalling ? `正在启动 ${progress.done} / ${progress.total}` : `共 ${selectedApps.length} 个应用`}
              </span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setConfirming(false)} disabled={uninstalling}>
                  取消
                </button>
                <button className="btn-primary" onClick={() => void runUninstall()} disabled={uninstalling}>
                  {uninstalling ? '正在卸载…' : '开始卸载'}
                </button>
              </div>
            </>
          }
        >
          {selectedApps.map((app) => (
            <div className="clean-item" key={app.id}>
              <span className="clean-item-name">{app.name}</span>
              <span className="clean-item-size">
                {app.size ?? (app.size_bytes ? formatGB(app.size_bytes, 2) : '大小未知')}
              </span>
            </div>
          ))}
        </Modal>
      ) : null}
    </div>
  )
}
