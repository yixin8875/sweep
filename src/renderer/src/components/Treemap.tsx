import { useEffect, useMemo, useRef, useState, type MouseEvent, type RefObject } from 'react'
import type { AnalyzeEntry } from '@shared/types'
import { formatBytes } from '../lib/format'

const PALETTE = [
  '#8a756a',
  '#9c7433',
  '#b45232',
  '#a97a5c',
  '#8d6a52',
  '#6f4633',
  '#a76f50',
  '#5e3a29',
  '#7d5a45',
  '#93613f',
  '#b08052',
  '#4c3226'
]

interface Box {
  x: number
  y: number
  w: number
  h: number
}

function sum(values: number[]): number {
  let total = 0
  for (const value of values) total += value
  return total
}

function worst(row: number[], side: number): number {
  if (row.length === 0) return Number.POSITIVE_INFINITY
  const rowSum = sum(row)
  if (rowSum <= 0 || side <= 0) return Number.POSITIVE_INFINITY
  const largest = Math.max(...row)
  const smallest = Math.max(Math.min(...row), 0.000001)
  return Math.max((side * side * largest) / (rowSum * rowSum), (rowSum * rowSum) / (side * side * smallest))
}

function squarify(values: number[], box: Box): Box[] {
  const result: Box[] = []
  let remaining = [...values]
  let { x, y, w, h } = box

  while (remaining.length > 0) {
    const side = Math.min(w, h)
    let row: number[] = []
    let index = 0
    let best = Number.POSITIVE_INFINITY

    while (index < remaining.length) {
      const candidate = [...row, remaining[index]]
      const score = worst(candidate, side)
      if (row.length === 0 || score <= best) {
        row = candidate
        best = score
        index += 1
      } else {
        break
      }
    }

    const rowSum = sum(row)
    if (w >= h) {
      const columnWidth = h > 0 ? rowSum / h : 0
      let cursor = y
      for (const value of row) {
        const height = columnWidth > 0 ? value / columnWidth : 0
        result.push({ x, y: cursor, w: columnWidth, h: height })
        cursor += height
      }
      x += columnWidth
      w -= columnWidth
    } else {
      const rowHeight = w > 0 ? rowSum / w : 0
      let cursor = x
      for (const value of row) {
        const width = rowHeight > 0 ? value / rowHeight : 0
        result.push({ x: cursor, y, w: width, h: rowHeight })
        cursor += width
      }
      y += rowHeight
      h -= rowHeight
    }

    remaining = remaining.slice(row.length)
  }

  return result
}

function useSize<T extends HTMLElement>(): [RefObject<T>, { width: number; height: number }] {
  const ref = useRef<T>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })

  useEffect(() => {
    const element = ref.current
    if (!element) return
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0]
      if (!entry) return
      const { width, height } = entry.contentRect
      setSize({ width, height })
    })
    observer.observe(element)
    setSize({ width: element.clientWidth, height: element.clientHeight })
    return () => observer.disconnect()
  }, [])

  return [ref, size]
}

interface TreemapProps {
  entries: AnalyzeEntry[]
  selected: string | null
  loading?: boolean
  onSelect: (entry: AnalyzeEntry) => void
  onOpen: (entry: AnalyzeEntry) => void
  onContext: (entry: AnalyzeEntry, event: MouseEvent) => void
}

export function Treemap({
  entries,
  selected,
  loading,
  onSelect,
  onOpen,
  onContext
}: TreemapProps): JSX.Element {
  const [ref, size] = useSize<HTMLDivElement>()

  const layouts = useMemo(() => {
    const items = entries
      .filter((entry) => entry.size > 0)
      .slice()
      .sort((a, b) => b.size - a.size)
      .slice(0, 14)

    if (items.length === 0 || size.width < 10 || size.height < 10) return []
    const total = sum(items.map((item) => item.size))
    if (total <= 0) return []

    const scale = (size.width * size.height) / total
    const boxes = squarify(items.map((item) => item.size * scale), {
      x: 0,
      y: 0,
      w: size.width,
      h: size.height
    })

    return items.map((item, index) => ({
      entry: item,
      box: boxes[index],
      color: PALETTE[index % PALETTE.length]
    }))
  }, [entries, size])

  return (
    <div className="treemap" ref={ref}>
      {loading && layouts.length === 0
        ? Array.from({ length: 9 }).map((_, index) => (
            <div
              className="tm-skeleton"
              key={index}
              style={{
                left: `${(index % 3) * 33.5}%`,
                top: `${Math.floor(index / 3) * 33.5}%`,
                width: '32%',
                height: '32%'
              }}
            />
          ))
        : null}
      {layouts.map(({ entry, box, color }) => {
        const left = box.x + 3
        const top = box.y + 3
        const width = Math.max(0, box.w - 6)
        const height = Math.max(0, box.h - 6)
        const compact = width < 96 || height < 54
        const tiny = width < 66 || height < 46
        return (
          <div
            key={entry.path}
            className={entry.path === selected ? 'tm-tile selected' : 'tm-tile'}
            style={{ left, top, width, height, background: color }}
            onClick={() => onSelect(entry)}
            onDoubleClick={() => entry.is_dir && onOpen(entry)}
            onContextMenu={(event) => {
              event.preventDefault()
              onContext(entry, event)
            }}
            title={entry.path}
          >
            {!tiny ? (
              <div className="tm-label">
                {!compact || height > 72 ? (
                  <span className="tm-icon">
                    <FolderGlyph size={compact ? 15 : 17} />
                  </span>
                ) : null}
                <span className="tm-name">{entry.name}</span>
                {height > 54 ? <span className="tm-size">{formatBytes(entry.size)}</span> : null}
              </div>
            ) : null}
          </div>
        )
      })}
    </div>
  )
}

export function FolderGlyph({ size = 17 }: { size?: number }): JSX.Element {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M2.5 5.5a1 1 0 0 1 1-1h3.3l1.6 1.8h7.6a1 1 0 0 1 1 1v6.7a1 1 0 0 1-1 1h-12a1 1 0 0 1-1-1z" />
    </svg>
  )
}
