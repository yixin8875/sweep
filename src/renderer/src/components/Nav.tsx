import type { TabKey } from '@shared/types'
import { SweepMark } from './SweepMark'

const TABS: Array<{ key: TabKey; label: string }> = [
  { key: 'clean', label: '清理' },
  { key: 'software', label: '软件' },
  { key: 'optimize', label: '优化' },
  { key: 'analyze', label: '分析' },
  { key: 'status', label: '状态' }
]

interface NavProps {
  active: TabKey
  onChange: (tab: TabKey) => void
}

export function Nav({ active, onChange }: NavProps): JSX.Element {
  return (
    <nav className="nav">
      <button
        className="brand"
        title="Sweep"
        onClick={() => onChange('clean')}
        aria-label="Sweep"
      >
        <SweepMark />
      </button>
      {TABS.map((tab, index) => {
        const isActive = tab.key === active
        return (
          <button
            key={tab.key}
            className={isActive ? 'nav-tab active' : 'nav-tab'}
            onClick={() => onChange(tab.key)}
            title={`Ctrl+${index + 1}`}
            aria-current={isActive ? 'page' : undefined}
          >
            {isActive && <span className="nav-pill" />}
            <span className="nav-label">{tab.label}</span>
          </button>
        )
      })}
    </nav>
  )
}
