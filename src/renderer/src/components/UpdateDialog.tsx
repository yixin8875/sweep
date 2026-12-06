import { useEffect, useState } from 'react'
import type { UpdateInfo, UpdateProgress } from '@shared/types'
import { formatBytes } from '../lib/format'
import { Modal } from './Modal'

interface UpdateDialogProps {
  info: UpdateInfo
  onClose: () => void
  /** Persistently ignore this exact version; plain close is only "later". */
  onSkip: () => void
}

export function UpdateDialog({ info, onClose, onSkip }: UpdateDialogProps): JSX.Element {
  const [busy, setBusy] = useState(false)
  const [progress, setProgress] = useState<UpdateProgress | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => window.sweep.update.onProgress(setProgress), [])

  const install = async (): Promise<void> => {
    setBusy(true)
    setError(null)
    setProgress({ phase: 'downloading', downloaded: 0, total: null })
    try {
      await window.sweep.update.install()
    } catch (cause) {
      setError(String(cause) || '更新安装失败')
      setBusy(false)
    }
  }

  const percent =
    progress?.total && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : null
  const progressLabel =
    progress?.phase === 'installing'
      ? '正在安装，应用即将重新启动…'
      : progress
        ? `正在下载… ${formatBytes(progress.downloaded)}${
            progress.total ? ` / ${formatBytes(progress.total)}` : ''
          }`
        : null

  return (
    <Modal
      title={`发现新版本 ${info.version}`}
      desc={`当前版本 ${info.currentVersion}，更新来自 GitHub Releases。`}
      onClose={() => {
        if (!busy) onClose()
      }}
      footer={
        <>
          <span className="sheet-note">
            安装会关闭 Sweep，完成后自动重新打开。
            <button className="linkbtn update-skip" disabled={busy} onClick={onSkip}>
              跳过此版本
            </button>
          </span>
          <div className="sheet-actions">
            <button className="btn-quiet" disabled={busy} onClick={onClose}>
              稍后
            </button>
            <button className="btn-primary" disabled={busy} onClick={() => void install()}>
              {busy ? '正在更新…' : '下载并安装'}
            </button>
          </div>
        </>
      }
    >
      <div className="update-dialog">
        {info.date ? <div className="update-date">发布于 {info.date}</div> : null}
        <div className="update-notes">{info.body?.trim() || '此版本没有附更新说明。'}</div>
        {progressLabel ? (
          <div className="update-progress">
            <div
              className={`update-progress-track ${percent === null ? 'indeterminate' : ''}`}
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={percent ?? undefined}
            >
              <div
                className="update-progress-fill"
                style={percent === null ? undefined : { width: `${percent}%` }}
              />
            </div>
            <span>{progressLabel}</span>
          </div>
        ) : null}
        {error ? <div className="update-error">{error}</div> : null}
      </div>
    </Modal>
  )
}
