import { useCallback, useEffect, useState } from 'react'
import type { TabKey } from '@shared/types'
import { Titlebar } from './components/Titlebar'
import { Nav } from './components/Nav'
import { Toaster } from './lib/toast'
import { CleanScreen } from './screens/CleanScreen'
import { SoftwareScreen } from './screens/SoftwareScreen'
import { OptimizeScreen } from './screens/OptimizeScreen'
import { AnalyzeScreen } from './screens/AnalyzeScreen'
import { StatusScreen } from './screens/StatusScreen'

const TABS: TabKey[] = ['clean', 'software', 'optimize', 'analyze', 'status']

export default function App(): JSX.Element {
  const [tab, setTab] = useState<TabKey>('clean')
  const [visited, setVisited] = useState<Set<TabKey>>(() => new Set(['clean']))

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
      <Titlebar />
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
      <Toaster />
    </div>
  )
}
