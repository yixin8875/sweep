import { useCallback, useEffect, useRef, useState } from 'react'
import type { CleanPreview, TaskResult } from '@shared/types'
import { Modal } from '../components/Modal'
import { Planet } from '../components/Planet'
import { formatBytes } from '../lib/format'
import { toast } from '../lib/toast'

interface CleanScreenProps {
  active: boolean
}

function statusTitle(result: TaskResult | null, cleaning: boolean): string {
  if (cleaning) return '正在清理'
  if (!result) return '清理结束'
  switch (result.status) {
    case 'completed':
      return '清理完成'
    case 'cancelled':
      return '清理已停止'
    case 'timeout':
      return '清理超时'
    default:
      return '清理未完成'
  }
}

function statusNote(result: TaskResult | null, cleaning: boolean): string {
  if (cleaning) return '正在执行 mo clean，输出如下'
  if (!result) return ''
  if (result.status === 'completed') {
    return `${formatBytes(result.freedBytes)} 已释放${result.summary ? ` · ${result.summary}` : ''}`
  }
  return result.error ?? '请查看输出末尾的错误信息'
}

export function CleanScreen({ active }: CleanScreenProps): JSX.Element {
  const [preview, setPreview] = useState<CleanPreview | null>(null)
  const [scanning, setScanning] = useState(false)
  const [cleaning, setCleaning] = useState(false)
  const [showResult, setShowResult] = useState(false)
  const [showLog, setShowLog] = useState(false)
  const [lines, setLines] = useState<string[]>([])
  const [result, setResult] = useState<TaskResult | null>(null)
  const runId = useRef(-1)
  // While a new start-preview call is in flight its run id is still unknown,
  // so events for the previous run must be ignored instead of dropped by the
  // generic id check below.
  const ignoredRunId = useRef(-1)
  const started = useRef(false)
  const logRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    return window.sweep.clean.onPreview((next) => {
      if (next.runId === ignoredRunId.current) return
      // The backend can emit the first preview before startPreview resolves.
      // Adopt that id so early progress is not lost.
      if (runId.current === -1) runId.current = next.runId
      if (next.runId !== runId.current) return
      setPreview(next)
      if (next.done) setScanning(false)
      if (next.error) {
        setScanning(false)
        if (!next.error.includes('已取消')) toast(next.error)
      }
    })
  }, [])

  useEffect(() => {
    return window.sweep.clean.onOutput((event) => {
      setLines((current) => [...current.slice(-239), event.line])
    })
  }, [])

  useEffect(() => {
    const element = logRef.current
    if (element) element.scrollTop = element.scrollHeight
  }, [lines])

  const scan = useCallback(async () => {
    ignoredRunId.current = runId.current
    runId.current = -1
    setPreview(null)
    setShowResult(false)
    setScanning(true)
    try {
      const id = await window.sweep.clean.startPreview()
      // Keep an id adopted from an early event.
      if (runId.current === -1) runId.current = id
    } catch {
      runId.current = -1
      setScanning(false)
      toast('无法启动 Mole CLI 扫描，请检查 resources/mole-cli 是否完整')
    }
  }, [])

  useEffect(() => {
    if (active && !started.current) {
      started.current = true
      void scan()
    }
  }, [active, scan])

  const stopScan = async (): Promise<void> => {
    try {
      await window.sweep.clean.cancelPreview()
    } catch (error) {
      toast(String(error) || '无法停止扫描')
      return
    }
    setScanning(false)
    toast('已停止扫描')
  }

  const startClean = async (): Promise<void> => {
    setShowResult(false)
    setLines([])
    setResult(null)
    setShowLog(true)
    setCleaning(true)
    try {
      const outcome = await window.sweep.clean.run()
      setResult(outcome)
      if (outcome.ok) toast(`清理完成，释放 ${formatBytes(outcome.freedBytes)}`)
      else if (outcome.status === 'cancelled') toast('已停止清理')
      else toast(outcome.error ?? '清理未完成，请查看 Mole CLI 输出')
    } catch (error) {
      setShowLog(false)
      toast(String(error) || '清理失败')
    } finally {
      setCleaning(false)
      void scan()
    }
  }

  const stopClean = async (): Promise<void> => {
    try {
      await window.sweep.clean.cancel()
    } catch (error) {
      toast(String(error) || '无法停止清理')
      return
    }
    toast('已请求停止清理')
  }

  const total = preview?.totalBytes ?? 0
  const sections = preview?.sections ?? []
  const ready =
    !scanning && !cleaning && preview != null && total > 0 && !preview.error

  return (
    <div className="stage">
      <Planet name="earth" size={316} />
      <h1 className="stage-title">
        {preview?.error
          ? '扫描未完成'
          : total > 0
            ? `共 ${formatBytes(total)}`
            : scanning
              ? '正在扫描'
              : preview
                ? '没有可清理项目'
                : '开始扫描'}
      </h1>
      <div className="stage-sub">
        {scanning ? (
          <span>正在扫描可清理项目，dry-run 不会删除任何文件</span>
        ) : preview?.error ? (
          <>
            <span>{preview.error}</span>
            <span className="dot">·</span>
            <button className="linkbtn" onClick={() => void scan()} disabled={cleaning}>
              重新扫描
            </button>
          </>
        ) : preview ? (
          <>
            <span>可清理 {formatBytes(total)}</span>
            <span className="dot">·</span>
            <button className="linkbtn" onClick={() => void scan()} disabled={cleaning}>
              重新扫描
            </button>
          </>
        ) : (
          <span>使用 Mole CLI 的 dry-run 预览，不会删除任何文件</span>
        )}
      </div>

      {cleaning ? (
        <div className="stage-actions">
          <div className="scan-pill" style={{ marginTop: 0 }}>
            <span className="spinner" />
            正在清理…
          </div>
          <button className="ghost-btn" onClick={() => void stopClean()}>
            停止
          </button>
        </div>
      ) : scanning ? (
        <div className="stage-actions">
          <div className="scan-pill" style={{ marginTop: 0 }}>
            <span className="spinner" />
            扫描中，请稍候…
          </div>
          <button className="ghost-btn" onClick={() => void stopScan()}>
            停止扫描
          </button>
        </div>
      ) : preview && total > 0 && !preview.error ? (
        <button className="stage-btn" onClick={() => setShowResult(true)} disabled={!ready}>
          查看结果
        </button>
      ) : (
        <button className="stage-btn" onClick={() => void scan()}>
          开始扫描
        </button>
      )}

      {showResult && preview ? (
        <Modal
          title="可清理项目"
          desc="以下结果来自 mo clean --dry-run 的预览，确认后才会执行清理。"
          onClose={() => setShowResult(false)}
          footer={
            <>
              <span className="sheet-note">
                {preview.permissionLimited
                  ? '部分目录权限不足，已跳过 · '
                  : preview.partial
                    ? '扫描仍在进行，数字还会变化 · '
                    : ''}
                共 {preview.itemCount} 项
              </span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setShowResult(false)}>
                  取消
                </button>
                <button
                  className="btn-primary"
                  disabled={total <= 0}
                  onClick={() => void startClean()}
                >
                  清理 {formatBytes(total)}
                </button>
              </div>
            </>
          }
        >
          <div className="clean-total">
            <strong>{formatBytes(total)}</strong>
            <span>可释放空间</span>
          </div>
          {sections.map((section) => (
            <div className="clean-section" key={section.name}>
              <div className="clean-section-head">
                {section.name}
                <span>{formatBytes(section.items.reduce((sum, item) => sum + item.sizeBytes, 0))}</span>
              </div>
              {section.items.map((item, index) => (
                <div className="clean-item" key={`${section.name}-${item.name}-${index}`}>
                  <span className="clean-item-name">{item.name}</span>
                  <span className="clean-item-size">
                    {formatBytes(item.sizeBytes)}
                    {item.count > 0 ? ` · ${item.count} 项` : ''}
                  </span>
                </div>
              ))}
            </div>
          ))}
          {sections.length === 0 ? <div className="sheet-desc">没有发现可清理的项目。</div> : null}
        </Modal>
      ) : null}

      {showLog ? (
        <Modal
          title={statusTitle(result, cleaning)}
          desc={statusNote(result, cleaning)}
          onClose={() => {
            if (!cleaning) setShowLog(false)
          }}
          footer={
            <>
              <span className="sheet-note">
                {result?.outputTail.length
                  ? `最后 ${result.outputTail.length} 行输出已保留`
                  : '输出可能包含英文'}
              </span>
              <div className="sheet-actions">
                {cleaning ? (
                  <button className="btn-quiet" onClick={() => void stopClean()}>
                    停止
                  </button>
                ) : (
                  <button className="btn-primary" onClick={() => setShowLog(false)}>
                    完成
                  </button>
                )}
              </div>
            </>
          }
        >
          <div className="log-view" ref={logRef}>
            {lines.length === 0 ? (
              <div className="log-line muted">等待 Mole CLI 输出…</div>
            ) : (
              lines.map((line, index) => (
                <div className="log-line" key={index}>
                  {line}
                </div>
              ))
            )}
          </div>
        </Modal>
      ) : null}
    </div>
  )
}
