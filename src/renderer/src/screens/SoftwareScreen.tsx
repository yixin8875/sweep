import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type {
  LeftoverPayload,
  StartupItem,
  UninstallApp,
  UpdateItem,
  UpgradeItemResult,
  UpdatesPayload
} from '@shared/types'
import { Modal } from '../components/Modal'
import { formatBytes } from '../lib/format'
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
  const [appsError, setAppsError] = useState(false)
  const [sort, setSort] = useState<SortKey>('size')
  const [query, setQuery] = useState('')
  const [searchOpen, setSearchOpen] = useState(false)
  const [selected, setSelected] = useState<Set<string>>(() => new Set())
  const [confirming, setConfirming] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const [progress, setProgress] = useState({ done: 0, total: 0 })
  const [currentName, setCurrentName] = useState('')
  const [outcomes, setOutcomes] = useState<
    Record<string, { ok: boolean; removed?: boolean; message?: string }>
  >({})
  const [pendingRemoval, setPendingRemoval] = useState<Set<string>>(() => new Set())
  const [updates, setUpdates] = useState<UpdatesPayload | null>(null)
  const [startups, setStartups] = useState<StartupItem[] | null>(null)
  const [updatesLoading, setUpdatesLoading] = useState(false)
  const [startupsLoading, setStartupsLoading] = useState(false)
  const [startupBusy, setStartupBusy] = useState<Set<string>>(() => new Set())
  const [updatesError, setUpdatesError] = useState<string | null>(null)
  const [startupsError, setStartupsError] = useState(false)
  const [upgradeTargets, setUpgradeTargets] = useState<UpdateItem[] | null>(null)
  const [upgrading, setUpgrading] = useState(false)
  const [upgradePanel, setUpgradePanel] = useState(false)
  const [upgradeLines, setUpgradeLines] = useState<string[]>([])
  const [upgradeResults, setUpgradeResults] = useState<UpgradeItemResult[]>([])
  const [leftoverApp, setLeftoverApp] = useState<UninstallApp | null>(null)
  const [leftovers, setLeftovers] = useState<LeftoverPayload | null>(null)
  const [leftoverSelected, setLeftoverSelected] = useState<Set<string>>(() => new Set())
  const [leftoverBusy, setLeftoverBusy] = useState(false)
  const [registryEnabled, setRegistryEnabled] = useState(false)
  const [registryBusy, setRegistryBusy] = useState(false)
  const [isWindows, setIsWindows] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  const upgradeLogRef = useRef<HTMLDivElement>(null)
  // Every leftover-panel operation takes a token. Responses from an older
  // request must never replace data for the app currently shown.
  const leftoverRequestRef = useRef(0)
  // Guards rapid double-clicks before the busy state has re-rendered.
  const startupBusyRef = useRef<Set<string>>(new Set())
  // Apps whose interactive uninstaller was launched but which are still in
  // the list. They stay marked until a fresh scan can no longer find them.
  const pendingRemovalRef = useRef<Set<string>>(new Set())
  const pollTimersRef = useRef<number[]>([])
  const unmountedRef = useRef(false)

  useEffect(() => {
    return () => {
      unmountedRef.current = true
      pollTimersRef.current.forEach((timer) => window.clearTimeout(timer))
      pollTimersRef.current = []
    }
  }, [])

  useEffect(() => {
    return window.sweep.software.onIcon((id, icon) => {
      setIcons((current) => (current[id] === icon ? current : { ...current, [id]: icon }))
    })
  }, [])

  useEffect(() => {
    void window.sweep.app
      .platform()
      .then((platform) => setIsWindows(platform === 'windows'))
      .catch(() => {})
  }, [])

  useEffect(() => {
    return window.sweep.software.onUpgrade((progress) => {
      if (progress.line) {
        setUpgradeLines((current) => [...current.slice(-300), `[${progress.name}] ${progress.line}`])
      } else if (progress.status !== 'running') {
        const label =
          progress.status === 'succeeded'
            ? '升级完成'
            : progress.status === 'skipped'
              ? '已跳过'
              : progress.status === 'cancelled'
                ? '已取消'
                : '升级失败'
        setUpgradeLines((current) => [
          ...current.slice(-300),
          `[${progress.name}] ${label}${progress.message ? ` · ${progress.message}` : ''}`
        ])
        setUpgradeResults((current) => [
          ...current.filter((item) => item.id !== progress.id),
          {
            id: progress.id,
            name: progress.name,
            ok: progress.status === 'succeeded',
            status: progress.status,
            message: progress.message,
            needsRestart: progress.needsRestart
          }
        ])
      }
    })
  }, [])

  useEffect(() => {
    const element = upgradeLogRef.current
    if (element) element.scrollTop = element.scrollHeight
  }, [upgradeLines])

  const loadApps = useCallback(async (force = false): Promise<void> => {
    setLoading(true)
    setAppsError(false)
    try {
      const list = await window.sweep.software.list(force)
      setApps(list)
      setLoaded(true)
      // A forced refresh can drop apps that were uninstalled elsewhere; never
      // keep selection ids that no longer exist.
      setSelected((current) => {
        if (current.size === 0) return current
        const ids = new Set(list.map((app) => app.id))
        const next = new Set<string>()
        current.forEach((id) => {
          if (ids.has(id)) next.add(id)
        })
        return next.size === current.size ? current : next
      })
    } catch (error) {
      setAppsError(true)
      toast(String(error) || '无法读取已安装软件列表，请检查 Mole CLI')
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

  // An interactive uninstaller can take minutes and the app stays in the
  // registry until the user finishes it. Poll a fresh list in the background
  // so a completed uninstall drops off the list without another manual refresh.
  const watchRemoval = useCallback((ids: string[]): void => {
    ids.forEach((id) => pendingRemovalRef.current.add(id))
    setPendingRemoval(new Set(pendingRemovalRef.current))
    if (pollTimersRef.current.length > 0) return
    const poll = async (): Promise<void> => {
      const delays = [4000, 10000, 20000]
      let scanFailures = 0
      for (const delay of delays) {
        await new Promise<void>((resolve) => {
          pollTimersRef.current.push(window.setTimeout(resolve, delay))
        })
        if (unmountedRef.current) return
        try {
          const list = await window.sweep.software.list(true)
          if (unmountedRef.current) return
          const present = new Set(list.map((entry) => entry.id))
          pendingRemovalRef.current.forEach((id) => {
            if (!present.has(id)) pendingRemovalRef.current.delete(id)
          })
          setApps(list)
          setPendingRemoval(new Set(pendingRemovalRef.current))
          if (pendingRemovalRef.current.size === 0) break
        } catch {
          // A transient scan failure is not proof the app is gone; keep waiting.
          scanFailures += 1
        }
      }
      pollTimersRef.current = []
      if (unmountedRef.current) return
      if (pendingRemovalRef.current.size > 0) {
        const left = pendingRemovalRef.current.size
        pendingRemovalRef.current = new Set()
        setPendingRemoval(new Set())
        toast(
          scanFailures === delays.length
            ? '暂时无法确认卸载结果，请稍后手动刷新列表'
            : `${left} 个应用仍在列表中，请完成弹出窗口中的卸载步骤后刷新`
        )
      }
    }
    void poll()
  }, [])

  const runUninstall = async (): Promise<void> => {
    const targets = selectedApps
    if (targets.length === 0 || uninstalling) return
    setUninstalling(true)
    setProgress({ done: 0, total: targets.length })
    setOutcomes({})
    setCurrentName(targets[0]?.name ?? '')
    const removedIds: string[] = []
    const launchedIds: string[] = []
    const failures: string[] = []
    for (let index = 0; index < targets.length; index += 1) {
      const app = targets[index]
      setProgress({ done: index, total: targets.length })
      setCurrentName(app.name)
      if (app.unsupportedReason) {
        failures.push(`${app.name}：${app.unsupportedReason}`)
        setOutcomes((current) => ({
          ...current,
          [app.id]: { ok: false, message: app.unsupportedReason }
        }))
        continue
      }
      try {
        const result = await window.sweep.software.uninstall(app.id)
        if (!result.ok) {
          const message = result.message ?? '卸载失败'
          failures.push(`${app.name}：${message}`)
          setOutcomes((current) => ({ ...current, [app.id]: { ok: false, message } }))
        } else if (result.removed === true) {
          removedIds.push(app.id)
          setOutcomes((current) => ({ ...current, [app.id]: { ok: true, removed: true } }))
        } else {
          launchedIds.push(app.id)
          setOutcomes((current) => ({
            ...current,
            [app.id]: { ok: true, removed: false, message: result.message }
          }))
        }
      } catch (error) {
        const message = String(error) || '卸载失败'
        failures.push(`${app.name}：${message}`)
        setOutcomes((current) => ({ ...current, [app.id]: { ok: false, message } }))
      }
    }
    setProgress({ done: targets.length, total: targets.length })
    setUninstalling(false)
    setConfirming(false)
    setSelected(new Set())
    // Apps already removed (MSIX/Appx, macOS) disappear immediately instead of
    // lingering until the slower rescan finishes.
    if (removedIds.length > 0) {
      const gone = new Set(removedIds)
      setApps((current) => current.filter((app) => !gone.has(app.id)))
    }
    if (launchedIds.length > 0) watchRemoval(launchedIds)
    const parts: string[] = []
    if (removedIds.length > 0) parts.push(`已卸载 ${removedIds.length} 个应用`)
    if (launchedIds.length > 0) {
      parts.push(`${launchedIds.length} 个已启动卸载程序，请在弹出窗口中完成`)
    }
    if (failures.length > 0) {
      parts.push(`${failures.length} 个失败：${failures[0]}${failures.length > 1 ? ' 等' : ''}`)
    }
    toast(parts.join('；') || '没有应用被卸载')
  }

  const startUpgrade = async (items: UpdateItem[]): Promise<void> => {
    if (items.length === 0 || upgrading) return
    setUpgradeTargets(null)
    setUpgradePanel(true)
    setUpgrading(true)
    setUpgradeLines([])
    setUpgradeResults([])
    try {
      const result = await window.sweep.software.upgradeAll(items.map((item) => item.id))
      setUpgradeResults(result.items)
      if (result.ok) toast('全部升级完成')
      else if (result.cancelled) toast('已停止升级')
      else toast('部分项目升级失败，请查看日志')
      await loadUpdates()
      void loadApps(true)
    } catch (error) {
      toast(String(error) || '升级失败')
    } finally {
      setUpgrading(false)
    }
  }

  const cancelUpgrade = async (): Promise<void> => {
    try {
      await window.sweep.software.cancelUpgrade()
    } catch (error) {
      toast(String(error) || '无法停止升级')
      return
    }
    toast('已请求停止升级')
  }

  const closeLeftovers = (): void => {
    if (leftoverBusy) return
    leftoverRequestRef.current += 1
    setLeftoverApp(null)
    setLeftovers(null)
    setLeftoverSelected(new Set())
  }

  const openLeftovers = async (app: UninstallApp): Promise<void> => {
    const request = leftoverRequestRef.current + 1
    leftoverRequestRef.current = request
    setLeftoverApp(app)
    setLeftovers(null)
    setLeftoverSelected(new Set())
    try {
      const [payload, settings] = await Promise.all([
        window.sweep.software.leftovers(app.id),
        window.sweep.settings.get().catch(() => null)
      ])
      if (leftoverRequestRef.current !== request) return
      setLeftovers(payload)
      setRegistryEnabled(
        settings?.registryLeftovers ??
          payload.items.some((item) => item.source === 'registry')
      )
    } catch (error) {
      if (leftoverRequestRef.current !== request) return
      toast(String(error))
      setLeftoverApp(null)
    }
  }

  const toggleRegistryScan = async (next: boolean): Promise<void> => {
    if (!leftoverApp || registryBusy) return
    const appId = leftoverApp.id
    const request = leftoverRequestRef.current + 1
    leftoverRequestRef.current = request
    setRegistryBusy(true)
    setRegistryEnabled(next)
    // Saving the preference and re-scanning are two separate steps: a failed
    // scan must not pretend the saved preference was reverted.
    let saved = false
    try {
      const settings = await window.sweep.settings.get()
      await window.sweep.settings.save({ ...settings, registryLeftovers: next })
      saved = true
      const payload = await window.sweep.software.leftovers(appId)
      if (leftoverRequestRef.current !== request) return
      setLeftovers(payload)
      // Residue paths point into live profile data (AppData, ~/Library), so
      // never preselect them. The user must opt in to every item.
      setLeftoverSelected(new Set())
    } catch (error) {
      if (leftoverRequestRef.current !== request) return
      if (!saved) setRegistryEnabled(!next)
      toast(String(error) || '无法更新注册表扫描设置')
    } finally {
      setRegistryBusy(false)
    }
  }

  const toggleLeftover = (path: string): void => {
    setLeftoverSelected((current) => {
      const copy = new Set(current)
      if (copy.has(path)) copy.delete(path)
      else copy.add(path)
      return copy
    })
  }

  const trashLeftovers = async (): Promise<void> => {
    if (!leftoverApp || leftoverBusy || registryBusy) return
    const appId = leftoverApp.id
    const request = leftoverRequestRef.current + 1
    leftoverRequestRef.current = request
    const selectedItems = (leftovers?.items ?? []).filter((item) =>
      leftoverSelected.has(item.path)
    )
    const files = selectedItems
      .filter((item) => item.source === 'file')
      .map((item) => item.path)
    const keys = selectedItems
      .filter((item) => item.source === 'registry')
      .map((item) => item.path)
    if (files.length === 0 && keys.length === 0) return
    setLeftoverBusy(true)
    try {
      const fileResults =
        files.length > 0 ? await window.sweep.software.trashLeftovers(files) : []
      const keyResults =
        keys.length > 0 ? await window.sweep.software.removeRegistry(keys) : []
      const results = [...fileResults, ...keyResults]
      const failed = results.filter((result) => !result.ok)
      const parts: string[] = []
      const recycled = fileResults.filter((result) => result.ok).length
      const removed = keyResults.filter((result) => result.ok).length
      if (recycled > 0) parts.push(`${recycled} 个文件移入回收站`)
      if (removed > 0) parts.push(`${removed} 个注册表项已删除`)
      const summary = parts.length > 0 ? parts.join('，') : '没有项目被清理'
      toast(
        failed.length === 0
          ? summary
          : `${summary}，${failed.length} 项失败：${failed[0]?.error ?? '未知原因'}`
      )
      const payload = await window.sweep.software.leftovers(appId).catch(() => null)
      if (payload && leftoverRequestRef.current === request) {
        setLeftovers(payload)
        // Residue paths point into live profile data (AppData, ~/Library), so
        // never preselect them. The user must opt in to every item.
        setLeftoverSelected(new Set())
        if (payload.items.length === 0) setLeftoverApp(null)
      }
    } catch (error) {
      toast(String(error))
    } finally {
      setLeftoverBusy(false)
    }
  }

  const toggleStartup = async (item: StartupItem): Promise<void> => {
    if (startupBusyRef.current.has(item.id)) return
    startupBusyRef.current.add(item.id)
    setStartupBusy((current) => new Set(current).add(item.id))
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
    } finally {
      startupBusyRef.current.delete(item.id)
      setStartupBusy((current) => {
        const copy = new Set(current)
        copy.delete(item.id)
        return copy
      })
    }
  }

  const selectedLeftoverItems = (leftovers?.items ?? []).filter((item) =>
    leftoverSelected.has(item.path)
  )
  const selectedFileCount = selectedLeftoverItems.filter(
    (item) => item.source === 'file'
  ).length
  const selectedRegistryCount = selectedLeftoverItems.length - selectedFileCount
  const leftoverActionLabel =
    selectedRegistryCount > 0 && selectedFileCount > 0
      ? '清理所选项目'
      : selectedRegistryCount > 0
        ? '删除注册表项'
        : '移入回收站'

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
          {section === 'updates' && updates && updates.items.length > 0 ? (
            <button
              className="btn-primary toolbar-action"
              disabled={upgrading}
              onClick={() => setUpgradeTargets(updates.items)}
            >
              全部升级
            </button>
          ) : null}
        </div>
      </div>

      {section === 'uninstall' ? (
        <>
          <div className="list-meta">
            {appsError && apps.length === 0
              ? '无法读取已安装软件列表'
              : `已安装 App ${apps.length} 个 · ${formatBytes(installedBytes)}${
                  selected.size > 0 ? ` · 已选择 ${selected.size} 个` : ''
                }`}
          </div>
          <div className="sw-list">
            {loading && apps.length === 0 ? (
              <div className="empty-state">
                <span className="spinner" />
                正在读取已安装软件…
              </div>
            ) : appsError && apps.length === 0 ? (
              <div className="empty-state">
                <svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.2">
                  <rect x="3" y="5" width="18" height="14" rx="2.5" />
                  <path d="M3 9h18M8 13h3" />
                </svg>
                无法读取已安装软件列表
                <button className="linkbtn" onClick={() => void loadApps(true)}>
                  重试
                </button>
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
                const pending = pendingRemoval.has(app.id)
                return (
                  <div
                    className={`sw-row ${checked ? 'selected' : ''} ${pending ? 'pending' : ''}`}
                    key={app.id}
                    onClick={() => {
                      if (!pending) toggle(app.id)
                    }}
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
                        {pending ? <span className="scope-chip">卸载中</span> : null}
                      </div>
                      <div className="sw-sub">
                        {pending
                          ? '等待卸载程序完成…'
                          : app.unsupportedReason ??
                            ([app.version, app.size].filter(Boolean).join(' · ') || app.source)}
                      </div>
                    </div>
                    <button
                      className="row-action"
                      title="检查卸载残留"
                      onClick={(event) => {
                        event.stopPropagation()
                        void openLeftovers(app)
                      }}
                    >
                      残留
                    </button>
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
                  <button
                    className="row-action update-action"
                    disabled={upgrading}
                    onClick={() => setUpgradeTargets([item])}
                  >
                    升级
                  </button>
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
              : '升级会逐个调用 winget / Homebrew，可能弹出系统授权窗口'}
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
                    disabled={startupBusy.has(item.id)}
                    aria-pressed={item.enabled}
                    aria-label={`${item.name} 开机启动`}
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
          desc="将依次卸载所选应用。MSIX/Appx 应用会为当前用户直接移除；传统程序会调用自带卸载程序，可能弹出确认窗口。"
          onClose={() => {
            if (!uninstalling) setConfirming(false)
          }}
          footer={
            <>
              <span className="sheet-note">
                {uninstalling
                  ? `正在卸载「${currentName}」 · ${Math.min(progress.done + 1, progress.total)} / ${progress.total}`
                  : `共 ${selectedApps.length} 个应用`}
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
          {selectedApps.map((app, index) => {
            const outcome = outcomes[app.id]
            const active = uninstalling && progress.done === index
            return (
              <div className="clean-item" key={app.id}>
                <span className="clean-item-name">{app.name}</span>
                <span
                  className={`clean-item-size uninstall-state ${
                    outcome
                      ? outcome.ok
                        ? outcome.removed === false
                          ? 'wait'
                          : 'done'
                        : 'error'
                      : active
                        ? 'active'
                        : ''
                  }`}
                >
                  {outcome ? (
                    outcome.ok ? (
                      outcome.removed === false ? (
                        '等待卸载程序'
                      ) : (
                        '已卸载'
                      )
                    ) : (
                      '失败'
                    )
                  ) : active ? (
                    <>
                      <span className="spinner" />
                      正在卸载
                    </>
                  ) : (
                    '等待'
                  )}
                </span>
              </div>
            )
          })}
          <div className="sheet-desc">
            移除系统内置应用可能影响系统功能，Windows 也可能在之后重新安装它们。
          </div>
        </Modal>
      ) : null}

      {upgradeTargets ? (
        <Modal
          title="升级软件"
          desc="将逐个调用 winget（Windows）或 Homebrew（macOS）。升级期间可能弹出系统授权窗口。"
          onClose={() => setUpgradeTargets(null)}
          footer={
            <>
              <span className="sheet-note">共 {upgradeTargets.length} 项 · 升级时请保持网络连接</span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setUpgradeTargets(null)}>
                  取消
                </button>
                <button className="btn-primary" onClick={() => void startUpgrade(upgradeTargets)}>
                  开始升级
                </button>
              </div>
            </>
          }
        >
          {upgradeTargets.map((item) => (
            <div className="clean-item" key={item.id}>
              <span className="clean-item-name">{item.name}</span>
              <span className="clean-item-size">
                {item.current} → {item.available}
              </span>
            </div>
          ))}
        </Modal>
      ) : null}

      {upgradePanel ? (
        <Modal
          title={upgrading ? '正在升级' : '升级结束'}
          desc={
            upgrading
              ? '每个软件按顺序升级，输出实时显示在下方。可随时停止，已完成的升级不会回滚。'
              : `${upgradeResults.filter((item) => item.ok).length} / ${upgradeResults.length} 项升级成功`
          }
          onClose={() => {
            if (!upgrading) setUpgradePanel(false)
          }}
          footer={
            <>
              <span className="sheet-note">
                {upgrading
                  ? '停止后当前安装可能被中断，请谨慎操作'
                  : upgradeResults.some((item) => item.needsRestart)
                    ? '部分项目需要重启系统后才能生效'
                    : '升级结果已记录在上方日志'}
              </span>
              <div className="sheet-actions">
                {upgrading ? (
                  <button className="btn-quiet" onClick={() => void cancelUpgrade()}>
                    停止
                  </button>
                ) : (
                  <button className="btn-primary" onClick={() => setUpgradePanel(false)}>
                    完成
                  </button>
                )}
              </div>
            </>
          }
        >
          <div className="log-view" ref={upgradeLogRef}>
            {upgradeLines.length === 0 ? (
              <div className="log-line muted">等待升级程序输出…</div>
            ) : (
              upgradeLines.map((line, index) => (
                <div className="log-line" key={index}>
                  {line}
                </div>
              ))
            )}
          </div>
        </Modal>
      ) : null}

      {leftoverApp ? (
        <Modal
          title={`${leftoverApp.name} · 卸载残留`}
          desc={
            registryEnabled
              ? '只列出与软件名完全匹配的缓存目录和注册表键；默认都不勾选，删除注册表项前会自动导出备份。'
              : '只列出与软件名或 Bundle ID 完全匹配的缓存目录；默认不勾选，请逐项确认。应用仍在运行时，这些目录可能包含正在使用的数据。'
          }
          onClose={closeLeftovers}
          footer={
            <>
              <span className="sheet-note">
                {leftovers === null
                  ? '正在扫描残留…'
                  : `已选择 ${selectedFileCount} 个文件${
                      selectedRegistryCount > 0 ? ` · ${selectedRegistryCount} 个注册表项` : ''
                    } · ${formatBytes(
                      selectedLeftoverItems.reduce((sum, item) => sum + item.sizeBytes, 0)
                    )}`}
              </span>
              <div className="sheet-actions">
                <button className="btn-quiet" disabled={leftoverBusy} onClick={closeLeftovers}>
                  关闭
                </button>
                <button
                  className="btn-primary"
                  disabled={leftoverBusy || registryBusy || leftoverSelected.size === 0}
                  onClick={() => void trashLeftovers()}
                >
                  {leftoverBusy ? '正在清理…' : leftoverActionLabel}
                </button>
              </div>
            </>
          }
        >
          {isWindows ? (
            <label className="leftover-toggle">
              <input
                type="checkbox"
                checked={registryEnabled}
                disabled={registryBusy || leftoverBusy || leftovers === null}
                onChange={(event) => void toggleRegistryScan(event.target.checked)}
              />
              <span>
                <strong>同时扫描注册表残留</strong>
                <em>仅匹配软件名相关的键；删除前自动导出 .reg 备份</em>
              </span>
            </label>
          ) : null}
          {leftovers?.registryError ? (
            <div className="sheet-desc">注册表扫描未完成：{leftovers.registryError}</div>
          ) : null}
          {leftovers === null ? (
            <div className="empty-state">
              <span className="spinner" />
              {registryEnabled
                ? '正在扫描缓存、配置目录与注册表…'
                : '正在扫描缓存与配置目录…'}
            </div>
          ) : leftovers.items.length === 0 ? (
            <div className="sheet-desc">
              没有找到可清理的残留目录{registryEnabled ? '或注册表项' : ''}。
            </div>
          ) : (
            <div className="leftover-list">
              {leftovers.items.map((item) => (
                <label
                  className={`leftover-row ${item.trashable ? '' : 'disabled'}`}
                  key={item.path}
                >
                  <input
                    type="checkbox"
                    disabled={!item.trashable || leftoverBusy}
                    checked={leftoverSelected.has(item.path)}
                    onChange={() => toggleLeftover(item.path)}
                  />
                  <div className="leftover-main">
                    <div className="leftover-path" title={item.path}>
                      {item.path}
                    </div>
                    <div className="leftover-sub">
                      <span className="scope-chip">
                        {item.source === 'registry' ? '注册表' : item.kind}
                      </span>
                      {item.confidence === 'medium' ? (
                        <span className="scope-chip">匹配度中</span>
                      ) : null}
                      {item.needsAdmin ? <span className="scope-chip">需管理员</span> : null}
                      {!item.trashable ? (
                        <span className="scope-chip">
                          {item.source === 'registry' ? '需以管理员运行' : '受保护'}
                        </span>
                      ) : null}
                    </div>
                  </div>
                  <span className="leftover-size">
                    {item.source === 'registry' ? '注册表项' : formatBytes(item.sizeBytes)}
                  </span>
                </label>
              ))}
            </div>
          )}
        </Modal>
      ) : null}
    </div>
  )
}
