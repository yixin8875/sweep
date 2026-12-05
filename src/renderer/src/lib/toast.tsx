import { useEffect, useState } from 'react'

type Listener = (message: string) => void

const listeners = new Set<Listener>()
let nextId = 0

export function toast(message: string): void {
  for (const listener of listeners) listener(message)
}

interface ToastItem {
  id: number
  message: string
}

export function Toaster(): JSX.Element {
  const [items, setItems] = useState<ToastItem[]>([])

  useEffect(() => {
    const listener: Listener = (message) => {
      nextId += 1
      const id = nextId
      setItems((current) => [...current.slice(-2), { id, message }])
      window.setTimeout(() => {
        setItems((current) => current.filter((item) => item.id !== id))
      }, 3400)
    }
    listeners.add(listener)
    return () => {
      listeners.delete(listener)
    }
  }, [])

  return (
    <div className="toaster">
      {items.map((item) => (
        <div className="toast" key={item.id}>
          {item.message}
        </div>
      ))}
    </div>
  )
}
