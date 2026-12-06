import { useEffect } from 'react'

export function CleanScreenOverlay(): JSX.Element {
  useEffect(() => {
    const shownAt = Date.now()
    const exit = (): void => {
      void window.sweep.tray.closeCleanScreen().catch(() => undefined)
    }
    // Ignore the activation click WebView2 can deliver while the overlay is
    // being focused; only a deliberate click should dismiss it.
    const onMouse = (): void => {
      if (Date.now() - shownAt > 800) exit()
    }
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === 'Escape' || event.key === ' ') exit()
    }
    window.addEventListener('mousedown', onMouse)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('mousedown', onMouse)
      window.removeEventListener('keydown', onKey)
    }
  }, [])

  return (
    <div className="clean-overlay">
      <span>屏幕已清洁 · 点击任意位置退出</span>
      <span className="clean-overlay-hint">Esc 退出</span>
    </div>
  )
}
