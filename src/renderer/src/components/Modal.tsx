import { useEffect, type ReactNode } from 'react'

interface ModalProps {
  title: string
  desc?: string
  children?: ReactNode
  footer?: ReactNode
  onClose: () => void
  wide?: boolean
}

export function Modal({ title, desc, children, footer, onClose, wide }: ModalProps): JSX.Element {
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [onClose])

  return (
    <div
      className="overlay"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div className="sheet" style={wide ? { width: 'min(940px, 92vw)' } : undefined}>
        <header className="sheet-head">
          <div className="sheet-title">{title}</div>
          {desc ? <div className="sheet-desc">{desc}</div> : null}
        </header>
        <button className="sheet-close" onClick={onClose} title="关闭">
          <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" strokeWidth="1.2">
            <path d="M2 2l8 8M10 2l-8 8" />
          </svg>
        </button>
        <div className="sheet-body">{children}</div>
        {footer ? <footer className="sheet-foot">{footer}</footer> : null}
      </div>
    </div>
  )
}
