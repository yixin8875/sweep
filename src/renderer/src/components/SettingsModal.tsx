import { useEffect, useMemo, useState } from 'react'
import type {
  DiagnosticsInfo,
  HistoryActionCounts,
  HistoryPayload,
  PermissionsInfo,
  Settings,
  UpdateInfo,
  WhitelistData
} from '@shared/types'
import { Modal } from './Modal'
import { toast } from '../lib/toast'

export type SettingsTab = 'general' | 'whitelist' | 'history' | 'permissions' | 'about'

interface SettingsModalProps {
  open: boolean
  initialTab?: SettingsTab
  onClose: () => void
  onUpdateAvailable: (info: UpdateInfo) => void
}

const TAB_LABELS: Array<{ key: SettingsTab; label: string }> = [
  { key: 'general', label: '常规' },
  { key: 'whitelist', label: '白名单' },
  { key: 'history', label: '历史' },
  { key: 'permissions', label: '权限' },
  { key: 'about', label: '关于' }
]

const INTERVALS = [
  { value: '1s', label: '1 秒' },
  { value: '2s', label: '2 秒' },
  { value: '5s', label: '5 秒' },
  { value: 'off', label: '关闭采样' }
]

function actionSummary(actions: HistoryActionCounts): string {
  const parts = (['removed', 'recycled', 'uninstalled', 'skipped', 'failed', 'other'] as const)
    .filter((key) => (actions[key] ?? 0) > 0)
    .map((key) => `${key} ${actions[key]}`)
  return parts.length ? parts.join(' · ') : '无文件操作'
}

export function SettingsModal({
  open,
  initialTab = 'general',
  onClose,
  onUpdateAvailable
}: SettingsModalProps): JSX.Element | null {
  const [tab, setTab] = useState<SettingsTab>(initialTab)
  const [settings, setSettings] = useState<Settings | null>(null)
  const [saving, setSaving] = useState(false)
  const [whitelist, setWhitelist] = useState<WhitelistData | null>(null)
  const [entry, setEntry] = useState('')
  const [history, setHistory] = useState<HistoryPayload | null>(null)
  const [historyLimit, setHistoryLimit] = useState(20)
  const [historyBusy, setHistoryBusy] = useState(false)
  const [permissions, setPermissions] = useState<PermissionsInfo | null>(null)
  const [diagnostics, setDiagnostics] = useState<DiagnosticsInfo | null>(null)
  const [updateChecking, setUpdateChecking] = useState(false)

  useEffect(() => {
    if (!open) return
    setTab(initialTab)
    void window.sweep.settings.get().then(setSettings).catch((error) => toast(String(error)))
    void window.sweep.whitelist.get().then(setWhitelist).catch((error) => toast(String(error)))
    void window.sweep.app
      .permissions()
      .then(setPermissions)
      .catch((error) => toast(String(error) || '无法读取权限信息'))
    void window.sweep.app
      .diagnostics()
      .then(setDiagnostics)
      .catch((error) => toast(String(error) || '无法读取诊断信息'))
  }, [open, initialTab])

  useEffect(() => {
    if (!open || tab !== 'history') return
    setHistoryBusy(true)
    void window.sweep.history
      .list(historyLimit)
      .then(setHistory)
      .catch((error) => toast(String(error)))
      .finally(() => setHistoryBusy(false))
  }, [open, tab, historyLimit])

  const dirty = useMemo(() => Boolean(settings), [settings])

  const patch = (partial: Partial<Settings>): void => {
    setSettings((current) => (current ? { ...current, ...partial } : current))
  }

  const patchClean = (partial: Partial<Settings['clean']>): void => {
    setSettings((current) =>
      current ? { ...current, clean: { ...current.clean, ...partial } } : current
    )
  }

  const save = async (closeAfter = false): Promise<void> => {
    if (!settings) return
    setSaving(true)
    try {
      const saved = await window.sweep.settings.save(settings)
      setSettings(saved)
      toast('设置已保存')
      if (closeAfter) onClose()
    } catch (error) {
      toast(String(error) || '保存设置失败')
      // The backend may have rejected the save after changing nothing (for
      // example when the autostart helper fails). Show the persisted values so
      // a failed save cannot leave an enabled checkbox that is not active.
      try {
        setSettings(await window.sweep.settings.get())
      } catch {
        // Keep the edited values; the toast explains the failure.
      }
    } finally {
      setSaving(false)
    }
  }

  const checkForUpdates = async (): Promise<void> => {
    setUpdateChecking(true)
    try {
      const info = await window.sweep.update.check()
      if (info) onUpdateAvailable(info)
      else toast('当前已是最新版本')
    } catch (error) {
      toast(String(error) || '检查更新失败')
    } finally {
      setUpdateChecking(false)
    }
  }

  const finishOnboarding = async (): Promise<void> => {
    if (!settings) {
      onClose()
      return
    }
    try {
      const saved = await window.sweep.settings.save({ ...settings, onboarded: true })
      setSettings(saved)
      onClose()
    } catch (error) {
      toast(String(error) || '无法保存设置')
    }
  }

  const addEntry = async (value: string): Promise<void> => {
    const trimmed = value.trim()
    if (!trimmed) return
    try {
      setWhitelist(await window.sweep.whitelist.add(trimmed))
      setEntry('')
      toast('已加入白名单')
    } catch (error) {
      toast(String(error))
    }
  }

  const browse = async (): Promise<void> => {
    try {
      const folder = await window.sweep.app.pickFolder()
      if (folder) await addEntry(folder)
    } catch (error) {
      toast(String(error))
    }
  }

  const removeEntry = async (value: string): Promise<void> => {
    try {
      setWhitelist(await window.sweep.whitelist.remove(value))
      toast('已从白名单移除')
    } catch (error) {
      toast(String(error))
    }
  }

  const exportHistory = async (): Promise<void> => {
    setHistoryBusy(true)
    try {
      const path = await window.sweep.history.export(historyLimit)
      toast(`已导出到 ${path}`)
    } catch (error) {
      toast(String(error))
    } finally {
      setHistoryBusy(false)
    }
  }

  if (!open) return null

  const footer =
    tab === 'general' ? (
      <>
        <span className="sheet-note">{dirty ? '修改后需保存才会生效' : '设置已是最新'}</span>
        <div className="sheet-actions">
          <button className="btn-quiet" onClick={onClose}>
            关闭
          </button>
          <button className="btn-primary" disabled={saving} onClick={() => void save()}>
            {saving ? '保存中…' : '保存设置'}
          </button>
        </div>
      </>
    ) : tab === 'permissions' && settings && !settings.onboarded ? (
      <>
        <span className="sheet-note">完成引导后可从标题栏齿轮重新打开</span>
        <div className="sheet-actions">
          <button className="btn-primary" onClick={() => void finishOnboarding()}>
            完成引导
          </button>
        </div>
      </>
    ) : tab === 'history' ? (
      <>
        <span className="sheet-note">本机记录，与应用统计口径可能不同</span>
        <div className="sheet-actions">
          <button className="btn-quiet" disabled={historyBusy} onClick={() => void exportHistory()}>
            导出 JSON
          </button>
        </div>
      </>
    ) : null

  return (
    <Modal
      title="设置"
      desc="清理选项、白名单、历史与系统权限"
      onClose={onClose}
      wide
      footer={footer}
    >
      <div className="settings">
        <nav className="settings-tabs" aria-label="设置分类">
          {TAB_LABELS.map((item) => (
            <button
              key={item.key}
              className={tab === item.key ? 'active' : ''}
              onClick={() => setTab(item.key)}
            >
              {item.label}
            </button>
          ))}
        </nav>

        <div className="settings-body">
          {tab === 'general' ? (
            settings ? (
              <>
                <section className="settings-section">
                  <h3>清理选项</h3>
                  <p className="settings-hint">
                    Mole CLI 的 Windows 深度清理开关；默认全部关闭，改动会用于预览和正式清理。
                  </p>
                  <label className="setting-check">
                    <input
                      type="checkbox"
                      checked={settings.clean.system}
                      onChange={(event) => patchClean({ system: event.target.checked })}
                    />
                    <span>系统级清理（需要管理员权限）</span>
                  </label>
                  <label className="setting-check">
                    <input
                      type="checkbox"
                      checked={settings.clean.gameMedia}
                      onChange={(event) => patchClean({ gameMedia: event.target.checked })}
                    />
                    <span>清理 90 天前的游戏录像与截图</span>
                  </label>
                  <label className="setting-check">
                    <input
                      type="checkbox"
                      checked={settings.clean.gpuShaders}
                      onChange={(event) => patchClean({ gpuShaders: event.target.checked })}
                    />
                    <span>清理 GPU 着色器缓存（游戏会在下次启动时重建）</span>
                  </label>
                </section>

                <section className="settings-section">
                  <h3>系统集成</h3>
                  <label className="setting-row">
                    <span>状态采样频率</span>
                    <select
                      value={settings.sampleInterval}
                      onChange={(event) => patch({ sampleInterval: event.target.value })}
                    >
                      {INTERVALS.map((item) => (
                        <option key={item.value} value={item.value}>
                          {item.label}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="setting-check">
                    <input
                      type="checkbox"
                      checked={settings.autostart}
                      onChange={(event) => patch({ autostart: event.target.checked })}
                    />
                    <span>开机时在托盘启动（不弹出主窗口）</span>
                  </label>
                  <label className="setting-check">
                    <input
                      type="checkbox"
                      checked={settings.notify}
                      onChange={(event) => patch({ notify: event.target.checked })}
                    />
                    <span>清理或优化结束时发送系统通知（仅窗口隐藏时）</span>
                  </label>
                  <label className="setting-check">
                    <input
                      type="checkbox"
                      checked={settings.autoCheckUpdates}
                      onChange={(event) => patch({ autoCheckUpdates: event.target.checked })}
                    />
                    <span>启动时自动检查 GitHub Releases 更新</span>
                  </label>
                  {diagnostics?.platform === 'windows' ? (
                    <label className="setting-check">
                      <input
                        type="checkbox"
                        checked={settings.registryLeftovers}
                        onChange={(event) =>
                          patch({ registryLeftovers: event.target.checked })
                        }
                      />
                      <span>
                        卸载残留中同时扫描注册表（高级）
                        <br />
                        <span className="settings-inline-hint">
                          仅匹配软件名相关的键，默认不勾选；删除前自动导出备份。
                        </span>
                      </span>
                    </label>
                  ) : null}
                </section>

                <section className="settings-section">
                  <h3>优化</h3>
                  <label className="setting-row">
                    <span>系统文件检查（SFC）</span>
                    <select
                      value={settings.sfcPolicy}
                      onChange={(event) => patch({ sfcPolicy: event.target.value })}
                    >
                      <option value="skip">跳过（推荐）</option>
                      <option value="ask">每次询问</option>
                    </select>
                  </label>
                  <label className="setting-row">
                    <span>语言</span>
                    <select value={settings.language} disabled>
                      <option value="zh">简体中文</option>
                    </select>
                  </label>
                  <p className="settings-hint">英文界面将在后续版本提供。</p>
                </section>
              </>
            ) : (
              <div className="settings-empty">正在读取设置…</div>
            )
          ) : null}

          {tab === 'whitelist' ? (
            <section className="settings-section">
              <h3>清理白名单</h3>
              <p className="settings-hint">
                列出的路径不会被 Mole 清理。文件保留原有注释与空行；移除只删除匹配的行。
              </p>
              <div className="settings-path">{whitelist?.path ?? '读取中…'}</div>
              <div className="whitelist-add">
                <input
                  value={entry}
                  placeholder="输入绝对路径，或浏览选择文件夹"
                  onChange={(event) => setEntry(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter') void addEntry(entry)
                  }}
                />
                <button className="btn-quiet" onClick={() => void browse()}>
                  浏览…
                </button>
                <button className="btn-primary" onClick={() => void addEntry(entry)}>
                  添加
                </button>
              </div>
              <div className="whitelist-list">
                {whitelist && whitelist.entries.length > 0 ? (
                  whitelist.entries.map((item) => (
                    <div className="whitelist-row" key={item}>
                      <span title={item}>{item}</span>
                      <button className="btn-quiet" onClick={() => void removeEntry(item)}>
                        移除
                      </button>
                    </div>
                  ))
                ) : (
                  <div className="settings-empty">白名单为空，Mole 会按默认保护规则清理。</div>
                )}
              </div>
            </section>
          ) : null}

          {tab === 'history' ? (
            <section className="settings-section">
              <div className="settings-inline">
                <h3>操作历史</h3>
                <select
                  value={historyLimit}
                  onChange={(event) => setHistoryLimit(Number(event.target.value))}
                >
                  {[20, 50, 100, 200].map((value) => (
                    <option key={value} value={value}>
                      最近 {value} 条
                    </option>
                  ))}
                </select>
              </div>
              <p className="settings-hint">
                来自 Mole CLI 的本机操作日志，与应用统计分开记录，两者可能不一致。
              </p>
              {historyBusy ? <div className="settings-empty">正在读取历史…</div> : null}
              {!historyBusy && history ? (
                <>
                  <h4 className="settings-subtitle">会话</h4>
                  {history.sessions.length === 0 ? (
                    <div className="settings-empty">还没有清理或优化记录。</div>
                  ) : (
                    <div className="history-list">
                      {history.sessions.map((session, index) => (
                        <details className="history-row" key={`${session.command}-${index}`}>
                          <summary>
                            <span className="history-command">{session.command}</span>
                            <span className="history-time">{session.started_at}</span>
                            <span className="history-meta">{actionSummary(session.actions)}</span>
                          </summary>
                          <div className="history-detail">
                            <div>操作数：{session.operation_count}</div>
                            {session.run_id ? <div>运行标识：{session.run_id}</div> : null}
                          </div>
                        </details>
                      ))}
                    </div>
                  )}
                  <h4 className="settings-subtitle">操作明细</h4>
                  {history.operations.length === 0 ? (
                    <div className="settings-empty">没有操作明细。</div>
                  ) : (
                    <div className="history-list">
                      {history.operations.map((operation, index) => (
                        <div className="history-operation" key={`${operation.timestamp}-${index}`}>
                          <span className="history-time">{operation.timestamp}</span>
                          <span className={`history-action ${operation.action}`}>
                            {operation.action}
                          </span>
                          <span className="history-path" title={operation.path}>
                            {operation.path}
                          </span>
                          {operation.detail ? (
                            <span className="history-meta">{operation.detail}</span>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  )}
                  {history.logs?.operations ? (
                    <div className="settings-path">日志：{history.logs.operations}</div>
                  ) : null}
                </>
              ) : null}
            </section>
          ) : null}

          {tab === 'permissions' ? (
            <section className="settings-section">
              <h3>权限检查</h3>
              <p className="settings-hint">
                部分清理与启动项需要额外权限；Sweep 不会主动提权，需要时请以管理员身份重新打开。
              </p>
              <div className="permission-row">
                <span>Mole CLI</span>
                <strong className={permissions?.cliFound ? 'ok' : 'warn'}>
                  {permissions?.cliFound
                    ? `已找到 · ${permissions.cliVersion?.trim() || '版本未知'}`
                    : '未找到'}
                </strong>
              </div>
              {permissions?.platform === 'macos' ? (
                <div className="permission-row">
                  <span>完全磁盘访问</span>
                  <strong className={permissions.fullDiskAccess ? 'ok' : 'warn'}>
                    {permissions.fullDiskAccess ? '已授权' : '未授权'}
                  </strong>
                </div>
              ) : null}
              <div className="permission-row">
                <span>管理员权限</span>
                <strong className={permissions?.isAdmin ? 'ok' : 'warn'}>
                  {permissions?.isAdmin ? '是' : '否'}
                </strong>
              </div>
              {permissions?.platform === 'macos' && !permissions.fullDiskAccess ? (
                <p className="settings-hint">
                  请在“系统设置 → 隐私与安全性 → 完全磁盘访问”中勾选 Sweep，然后重新启动应用。
                </p>
              ) : null}
              {permissions?.platform === 'windows' && !permissions.isAdmin ? (
                <p className="settings-hint">
                  系统级清理与 HKLM 启动项需要管理员权限：右键 Sweep → “以管理员身份运行”。
                </p>
              ) : null}
              <div className="settings-inline">
                {permissions?.platform === 'macos' ? (
                  <button
                    className="btn-quiet"
                    onClick={() =>
                      void window.sweep.app
                        .openPrivacySettings()
                        .catch((error) => toast(String(error)))
                    }
                  >
                    打开系统设置
                  </button>
                ) : null}
                <button
                  className="btn-quiet"
                  onClick={() =>
                    void window.sweep.app
                      .permissions()
                      .then(setPermissions)
                      .catch((error) => toast(String(error) || '无法读取权限信息'))
                  }
                >
                  重新检查
                </button>
              </div>
            </section>
          ) : null}

          {tab === 'about' ? (
            <section className="settings-section">
              <h3>关于 Sweep</h3>
              <div className="permission-row">
                <span>应用版本</span>
                <strong>{diagnostics?.appVersion ?? '读取中…'}</strong>
              </div>
              <div className="permission-row">
                <span>Mole CLI</span>
                <strong>{diagnostics?.cli.version?.trim() || '版本未知'}</strong>
              </div>
              <div className="permission-row">
                <span>平台</span>
                <strong>
                  {diagnostics?.platform ?? '—'} / {diagnostics?.arch ?? '—'}
                </strong>
              </div>
              <div className="permission-row">
                <span>更新来源</span>
                <strong>GitHub Releases</strong>
              </div>
              <div className="permission-row">
                <span>许可证</span>
                <strong>MIT（Mole CLI 依 GPL-3.0 分发）</strong>
              </div>
              <div className="settings-path">数据目录：{diagnostics?.dataDir ?? '—'}</div>
              <div className="settings-path">日志目录：{diagnostics?.logDir ?? '—'}</div>
              <div className="settings-path">
                白名单：{diagnostics?.whitelistPath ?? '—'}
              </div>
              <div className="settings-inline">
                <button
                  className="btn-quiet"
                  disabled={updateChecking}
                  onClick={() => void checkForUpdates()}
                >
                  {updateChecking ? '正在检查…' : '检查更新'}
                </button>
                <button
                  className="btn-quiet"
                  onClick={() =>
                    void window.sweep.app
                      .openDataDir()
                      .catch((error) => toast(String(error)))
                  }
                >
                  打开数据目录
                </button>
                <button
                  className="btn-quiet"
                  onClick={() =>
                    void window.sweep.app
                      .exportDiagnostics()
                      .then((path) => toast(`诊断已导出到 ${path}`))
                      .catch((error) => toast(String(error)))
                  }
                >
                  导出诊断
                </button>
                <button
                  className="btn-quiet"
                  onClick={() => {
                    if (settings) {
                      setSettings({ ...settings, onboarded: false })
                      setTab('permissions')
                    }
                  }}
                >
                  重新显示首次引导
                </button>
              </div>
            </section>
          ) : null}
        </div>
      </div>
    </Modal>
  )
}
