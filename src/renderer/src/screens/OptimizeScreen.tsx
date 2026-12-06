import { useEffect, useRef, useState } from 'react'
import type { TaskResult } from '@shared/types'
import { Modal } from '../components/Modal'
import { Planet } from '../components/Planet'
import { toast } from '../lib/toast'

interface OptimizeScreenProps {
  active: boolean
}

const OPTIMIZE_ITEMS = [
  '磁盘优化（TRIM / 碎片整理检查）',
  'DNS 缓存与网络刷新',
  '系统文件检查（按设置决定是否运行 SFC）',
  '磁盘健康与 Windows 更新状态检查'
]

function logTitle(result: TaskResult | null, running: boolean): string {
  if (running) return '正在优化'
  if (!result) return '优化结束'
  switch (result.status) {
    case 'completed':
      return '优化完成'
    case 'cancelled':
      return '优化已停止'
    case 'timeout':
      return '优化超时'
    default:
      return '优化未完成'
  }
}

export function OptimizeScreen({ active }: OptimizeScreenProps): JSX.Element {
  const [confirming, setConfirming] = useState(false)
  const [running, setRunning] = useState(false)
  const [showLog, setShowLog] = useState(false)
  const [lines, setLines] = useState<string[]>([])
  const [result, setResult] = useState<TaskResult | null>(null)
  const [sfcPolicy, setSfcPolicy] = useState('skip')
  const [runSfc, setRunSfc] = useState(false)
  const logRef = useRef<HTMLDivElement>(null)
  const activeRef = useRef(active)
  activeRef.current = active

  useEffect(() => {
    let cancelled = false
    const apply = (settings: { sfcPolicy: string }): void => {
      if (!cancelled) setSfcPolicy(settings.sfcPolicy)
    }
    void window.sweep.settings.get().then(apply).catch(() => {})
    // Settings can change while this screen stays mounted (for example the
    // Settings modal opened over it), so keep the policy in sync.
    const off = window.sweep.settings.onUpdated(apply)
    return () => {
      cancelled = true
      off()
    }
  }, [])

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
    setConfirming(false)
    setLines([])
    setResult(null)
    setRunning(true)
    setShowLog(true)
    try {
      const outcome = await window.sweep.optimize.run(sfcPolicy === 'ask' && runSfc)
      setResult(outcome)
      if (outcome.ok) toast('优化完成')
      else if (outcome.status === 'cancelled') toast('已停止优化')
      else toast(outcome.error ?? '优化未全部完成，请查看输出')
    } catch (error) {
      setShowLog(false)
      toast(String(error) || '优化失败')
    } finally {
      setRunning(false)
    }
  }

  const cancel = async (): Promise<void> => {
    await window.sweep.optimize.cancel()
    toast('已请求停止优化')
  }

  const done = result?.ok ?? false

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
        <button className="stage-btn" onClick={() => setConfirming(true)}>
          优化电脑
        </button>
      )}

      {confirming ? (
        <Modal
          title="确认优化"
          desc="Mole CLI 将依次执行以下检查与优化，不会删除个人文件。"
          onClose={() => setConfirming(false)}
          footer={
            <>
              <span className="sheet-note">
                {sfcPolicy === 'ask'
                  ? '按你的选择决定是否运行 SFC · 部分项目可能需要管理员权限'
                  : 'SFC 扫描已按设置跳过 · 部分项目可能需要管理员权限'}
              </span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setConfirming(false)}>
                  取消
                </button>
                <button className="btn-primary" onClick={() => void run()}>
                  开始优化
                </button>
              </div>
            </>
          }
        >
          {OPTIMIZE_ITEMS.map((item) => (
            <div className="clean-item" key={item}>
              <span className="clean-item-name">{item}</span>
            </div>
          ))}
          {sfcPolicy === 'ask' ? (
            <label className="setting-check">
              <input
                type="checkbox"
                checked={runSfc}
                onChange={(event) => setRunSfc(event.target.checked)}
              />
              <span>运行系统文件检查（SFC），可能需要数分钟</span>
            </label>
          ) : null}
        </Modal>
      ) : null}

      {showLog ? (
        <Modal
          title={logTitle(result, running)}
          desc={
            running
              ? 'Mole CLI 正在检查系统文件、磁盘与网络状态，这一步不会删除个人文件。'
              : result?.status === 'completed'
                ? '所有步骤已完成，日志保留在下方。'
                : result?.error ?? '请查看下方输出末尾的信息。'
          }
          onClose={() => {
            if (!running) setShowLog(false)
          }}
          footer={
            <>
              <span className="sheet-note">
                {running
                  ? sfcPolicy === 'ask' && runSfc
                    ? 'SFC 检查正在运行，可能需要数分钟'
                    : 'SFC 检查已跳过'
                  : result?.outputTail.length
                    ? `已保留最后 ${result.outputTail.length} 行输出`
                    : '输出可能包含英文'}
              </span>
              <div className="sheet-actions">
                {running ? (
                  <button className="btn-quiet" onClick={() => void cancel()}>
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
