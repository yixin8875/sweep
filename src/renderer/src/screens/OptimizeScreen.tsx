import { useEffect, useRef, useState } from 'react'
import { Modal } from '../components/Modal'
import { Planet } from '../components/Planet'
import { toast } from '../lib/toast'

interface OptimizeScreenProps {
  active: boolean
}

export function OptimizeScreen({ active }: OptimizeScreenProps): JSX.Element {
  const [running, setRunning] = useState(false)
  const [showLog, setShowLog] = useState(false)
  const [lines, setLines] = useState<string[]>([])
  const [done, setDone] = useState(false)
  const logRef = useRef<HTMLDivElement>(null)
  const activeRef = useRef(active)
  activeRef.current = active

  useEffect(() => {
    return window.sweep.optimize.onOutput((event) => {
      setLines((current) => [...current.slice(-240), event.line])
    })
  }, [])

  useEffect(() => {
    const element = logRef.current
    if (element) element.scrollTop = element.scrollHeight
  }, [lines])

  const run = async (): Promise<void> => {
    setLines([])
    setDone(false)
    setRunning(true)
    setShowLog(true)
    try {
      const result = await window.sweep.optimize.run()
      if (result.ok) {
        setDone(true)
        toast('优化完成')
      } else {
        toast('优化未全部完成，请查看输出')
      }
    } catch {
      toast('优化失败')
    } finally {
      setRunning(false)
      setShowLog(false)
    }
  }

  const cancel = async (): Promise<void> => {
    await window.sweep.optimize.cancel()
    toast('已请求停止优化')
  }

  return (
    <div className="stage">
      <Planet name="mercury" size={316} />
      <div className="stage-sub" style={{ marginTop: 30 }}>
        {running ? '正在优化系统，请保持电源接通' : done ? '优化完成 · 建议定期运行' : '近日疾如电，从容一拂间'}
      </div>
      {running ? (
        <div className="stage-actions">
          <div className="scan-pill" style={{ marginTop: 0 }}>
            <span className="spinner" />
            正在优化…
          </div>
          <button className="ghost-btn" onClick={() => void cancel()}>
            停止
          </button>
        </div>
      ) : (
        <button className="stage-btn" onClick={() => void run()}>
          优化电脑
        </button>
      )}

      {showLog ? (
        <Modal
          title="正在优化"
          desc="Mole CLI 正在检查系统文件、磁盘与网络状态，这一步不会删除个人文件。"
          onClose={() => undefined}
          footer={
            <>
              <span className="sheet-note">输出可能包含英文，SFC 检查会自动确认</span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => void cancel()} disabled={!running}>
                  停止
                </button>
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
