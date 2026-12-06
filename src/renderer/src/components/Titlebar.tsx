import { useEffect, useState } from 'react'

const isMac =
  /Mac OS X|Macintosh/.test(navigator.userAgent) || navigator.platform?.startsWith('Mac') === true

interface TitlebarProps {
  onOpenSettings?: () => void
}

export function Titlebar({ onOpenSettings }: TitlebarProps): JSX.Element {
  const [maximized, setMaximized] = useState(false)

  useEffect(() => {
    void window.sweep.window.isMaximized().then(setMaximized).catch(() => undefined)
    return window.sweep.window.onMaximized(setMaximized)
  }, [])

  return (
    <div
      className={`titlebar${isMac ? ' mac' : ''}`}
      data-tauri-drag-region
    >
      {isMac && (
        <div className="mac-controls">
          <button className="mac-btn close" title="关闭" onClick={() => window.sweep.window.close()} />
          <button
            className="mac-btn minimize"
            title="最小化"
            onClick={() => window.sweep.window.minimize()}
          />
          <button
            className="mac-btn zoom"
            title={maximized ? '还原' : '缩放'}
            onClick={() => window.sweep.window.toggleMaximize()}
          />
        </div>
      )}
      {!isMac && (
        <div className="win-controls">
          <button className="win-btn" title="最小化" onClick={() => window.sweep.window.minimize()}>
            <svg viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1">
              <path d="M1 5h8" />
            </svg>
          </button>
          <button
            className="win-btn"
            title={maximized ? '还原' : '最大化'}
            onClick={() => window.sweep.window.toggleMaximize()}
          >
            {maximized ? (
              <svg viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1">
                <rect x="1" y="3" width="6" height="6" rx="1" />
                <path d="M3.5 3V2a1 1 0 0 1 1-1H8a1 1 0 0 1 1 1v3.5a1 1 0 0 1-1 1H7" />
              </svg>
            ) : (
              <svg viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1">
                <rect x="1.5" y="1.5" width="7" height="7" rx="1" />
              </svg>
            )}
          </button>
          <button className="win-btn close" title="关闭" onClick={() => window.sweep.window.close()}>
            <svg viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1">
              <path d="M1 1l8 8M9 1L1 9" />
            </svg>
          </button>
        </div>
      )}
      <button className="titlebar-gear" title="设置" onClick={onOpenSettings}>
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.2">
          <circle cx="8" cy="8" r="2.2" />
          <path d="M8 1.4v1.7M8 12.9v1.7M1.4 8h1.7M12.9 8h1.7M3.3 3.3l1.2 1.2M11.5 11.5l1.2 1.2M12.7 3.3l-1.2 1.2M4.5 11.5l-1.2 1.2" />
        </svg>
      </button>
    </div>
  )
}
