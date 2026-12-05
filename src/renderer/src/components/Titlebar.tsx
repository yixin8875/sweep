import { useEffect, useState } from 'react'

const isMac =
  /Mac OS X|Macintosh/.test(navigator.userAgent) || navigator.platform?.startsWith('Mac') === true

export function Titlebar(): JSX.Element {
  const [maximized, setMaximized] = useState(false)

  useEffect(() => {
    void window.sweep.window.isMaximized().then(setMaximized)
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
    </div>
  )
}
