import { useEffect, useRef, type ReactNode } from 'react'

interface ModalProps {
  title: string
  desc?: string
  children?: ReactNode
  footer?: ReactNode
  onClose: () => void
  wide?: boolean
}

interface ModalEntry {
  id: symbol
  close: () => void
}

// Modals can be stacked (Settings over a task dialog, update over Settings).
// A single Escape must close only the topmost one, so each mounted modal
// registers itself and the handler checks whether it owns the top entry.
const modalStack: ModalEntry[] = []

export function Modal({ title, desc, children, footer, onClose, wide }: ModalProps): JSX.Element {
  const closeRef = useRef(onClose)
  closeRef.current = onClose
  const idRef = useRef(Symbol('modal'))

  useEffect(() => {
    const entry: ModalEntry = { id: idRef.current, close: () => closeRef.current() }
    modalStack.push(entry)
    const onKey = (event: KeyboardEvent): void => {
      if (event.key !== 'Escape') return
      if (modalStack[modalStack.length - 1]?.id !== entry.id) return
      event.preventDefault()
      entry.close()
    }
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('keydown', onKey)
      const index = modalStack.indexOf(entry)
      if (index >= 0) modalStack.splice(index, 1)
    }
  }, [])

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
