import { useCallback, useEffect, useRef, useState } from 'react'
import type { CleanPreview } from '@shared/types'
import { Modal } from '../components/Modal'
import { Planet } from '../components/Planet'
import { formatBytes } from '../lib/format'
import { toast } from '../lib/toast'

interface CleanScreenProps {
  active: boolean
}

export function CleanScreen({ active }: CleanScreenProps): JSX.Element {
  const [preview, setPreview] = useState<CleanPreview | null>(null)
  const [scanning, setScanning] = useState(false)
  const [cleaning, setCleaning] = useState(false)
  const [showResult, setShowResult] = useState(false)
  const started = useRef(false)

  useEffect(() => {
    return window.sweep.clean.onPreview((next) => {
      setPreview(next)
      if (next.done) setScanning(false)
      if (next.error) {
        setScanning(false)
        toast(next.error)
      }
    })
  }, [])

  const scan = useCallback(async () => {
    setPreview(null)
    setShowResult(false)
    setScanning(true)
    try {
      await window.sweep.clean.startPreview()
    } catch {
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

  const startClean = async (): Promise<void> => {
    setShowResult(false)
    setCleaning(true)
    try {
      const result = await window.sweep.clean.run()
      if (result.ok) toast(`清理完成，释放 ${formatBytes(result.freedBytes)}`)
      else toast('清理未完成，请查看 Mole CLI 输出')
    } catch {
      toast('清理失败')
    } finally {
      setCleaning(false)
      void scan()
    }
  }

  const stopClean = async (): Promise<void> => {
    await window.sweep.clean.cancel()
    toast('已请求停止清理')
  }

  const total = preview?.totalBytes ?? 0
  const sections = preview?.sections ?? []
  const ready = !scanning && !cleaning && preview != null && total > 0

  return (
    <div className="stage">
      <Planet name="earth" size={316} />
      <h1 className="stage-title">{total > 0 ? `共 ${formatBytes(total)}` : scanning ? '正在扫描' : '开始扫描'}</h1>
      <div className="stage-sub">
        {scanning ? (
          <span>正在扫描可清理项目，dry-run 不会删除任何文件</span>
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
        <div className="scan-pill">
          <span className="spinner" />
          扫描中，请稍候…
        </div>
      ) : (
        <button className="stage-btn" onClick={() => setShowResult(true)} disabled={!ready}>
          查看结果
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
                {preview.partial ? '部分目录需要管理员权限，已跳过 · ' : ''}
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
    </div>
  )
}
