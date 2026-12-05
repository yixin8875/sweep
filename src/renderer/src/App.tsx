import { useCallback, useEffect, useState } from 'react'
import type { TabKey } from '@shared/types'
import { Modal } from './components/Modal'
import { SettingsModal, type SettingsTab } from './components/SettingsModal'
import { Titlebar } from './components/Titlebar'
import { Nav } from './components/Nav'
import { Toaster } from './lib/toast'
import { CleanScreen } from './screens/CleanScreen'
import { SoftwareScreen } from './screens/SoftwareScreen'
import { OptimizeScreen } from './screens/OptimizeScreen'
import { AnalyzeScreen } from './screens/AnalyzeScreen'
import { StatusScreen } from './screens/StatusScreen'

const TABS: TabKey[] = ['clean', 'software', 'optimize', 'analyze', 'status']

const TASK_LABELS: Record<string, string> = {
  clean: '清理',
  optimize: '优化',
  preview: '扫描',
  upgrade: '升级'
}

export default function App(): JSX.Element {
  const [tab, setTab] = useState<TabKey>('clean')
  const [visited, setVisited] = useState<Set<TabKey>>(() => new Set(['clean']))
  const [quitKind, setQuitKind] = useState<string | null>(null)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('general')

  useEffect(() => {
    return window.sweep.app.onQuitRequested((kind) => setQuitKind(kind))
  }, [])

  useEffect(() => {
    let cancelled = false
    window.sweep.settings
      .get()
      .then((settings) => {
        if (cancelled || settings.onboarded) return
        setSettingsTab('permissions')
        setSettingsOpen(true)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  const quitNow = async (): Promise<void> => {
    try {
      await window.sweep.app.quit()
    } catch {
      setQuitKind(null)
    }
  }

  const select = useCallback((next: TabKey) => {
    setTab(next)
    setVisited((current) => {
      if (current.has(next)) return current
      const copy = new Set(current)
      copy.add(next)
      return copy
    })
  }, [])

  useEffect(() => {
    return window.sweep.tray.onNavigate((next) => {
      if ((TABS as string[]).includes(next)) select(next as TabKey)
    })
  }, [select])

  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (!event.ctrlKey || event.altKey || event.metaKey) return
      const index = Number.parseInt(event.key, 10)
      if (index >= 1 && index <= TABS.length) {
        event.preventDefault()
        select(TABS[index - 1])
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [select])

  return (
    <div className="app" data-tab={tab}>
      <Titlebar
        onOpenSettings={() => {
          setSettingsTab('general')
          setSettingsOpen(true)
        }}
      />
      <Nav active={tab} onChange={select} />
      <main className="screens">
        <section className={`screen ${tab === 'clean' ? 'active' : ''}`} aria-hidden={tab !== 'clean'}>
          <CleanScreen active={tab === 'clean'} />
        </section>
        <section className={`screen ${tab === 'software' ? 'active' : ''}`} aria-hidden={tab !== 'software'}>
          {visited.has('software') && <SoftwareScreen active={tab === 'software'} />}
        </section>
        <section className={`screen ${tab === 'optimize' ? 'active' : ''}`} aria-hidden={tab !== 'optimize'}>
          {visited.has('optimize') && <OptimizeScreen active={tab === 'optimize'} />}
        </section>
        <section className={`screen ${tab === 'analyze' ? 'active' : ''}`} aria-hidden={tab !== 'analyze'}>
          {visited.has('analyze') && <AnalyzeScreen active={tab === 'analyze'} />}
        </section>
        <section className={`screen ${tab === 'status' ? 'active' : ''}`} aria-hidden={tab !== 'status'}>
          {visited.has('status') && <StatusScreen active={tab === 'status'} />}
        </section>
      </main>
      {quitKind ? (
        <Modal
          title="任务正在进行"
          desc={`${TASK_LABELS[quitKind] ?? '后台'}任务尚未结束。现在退出会强制停止它，已经完成的操作不会回滚。`}
          onClose={() => setQuitKind(null)}
          footer={
            <>
              <span className="sheet-note">建议等待任务完成后再退出</span>
              <div className="sheet-actions">
                <button className="btn-quiet" onClick={() => setQuitKind(null)}>
                  继续等待
                </button>
                <button className="btn-primary" onClick={() => void quitNow()}>
                  停止并退出
                </button>
              </div>
            </>
          }
        >
          <div className="sheet-desc">
            退出时会先取消正在运行的 Mole CLI 及其子进程，再关闭 Sweep。
          </div>
        </Modal>
      ) : null}
      <SettingsModal
        open={settingsOpen}
        initialTab={settingsTab}
        onClose={() => setSettingsOpen(false)}
      />
      <Toaster />
    </div>
  )
}
