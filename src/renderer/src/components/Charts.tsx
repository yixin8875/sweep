import { useId } from 'react'
import { clamp } from '../lib/format'

type Point = [number, number]

function smoothPath(points: Point[]): string {
  if (points.length === 0) return ''
  if (points.length === 1) return `M ${points[0][0]} ${points[0][1]}`
  let d = `M ${points[0][0].toFixed(2)} ${points[0][1].toFixed(2)}`
  for (let i = 0; i < points.length - 1; i += 1) {
    const p0 = points[i - 1] ?? points[i]
    const p1 = points[i]
    const p2 = points[i + 1]
    const p3 = points[i + 2] ?? p2
    const c1x = p1[0] + (p2[0] - p0[0]) / 6
    const c1y = p1[1] + (p2[1] - p0[1]) / 6
    const c2x = p2[0] - (p3[0] - p1[0]) / 6
    const c2y = p2[1] - (p3[1] - p1[1]) / 6
    d += ` C ${c1x.toFixed(2)} ${c1y.toFixed(2)}, ${c2x.toFixed(2)} ${c2y.toFixed(2)}, ${p2[0].toFixed(2)} ${p2[1].toFixed(2)}`
  }
  return d
}

interface SparklineProps {
  data: number[]
  color: string
  fill?: boolean
  className?: string
  height?: number
  maxValue?: number
  minY?: number
}

export function Sparkline({
  data,
  color,
  fill = true,
  className,
  height = 40,
  maxValue,
  minY = 6
}: SparklineProps): JSX.Element {
  const gradientId = useId().replace(/[:]/g, '')
  const width = 100
  const samples = data.filter((value) => Number.isFinite(value))
  const values = samples.length >= 2 ? samples : [0, 0]
  const max = Math.max(maxValue ?? 0, ...values, 0.0001)
  const top = minY
  const bottom = height - 3
  const points: Point[] = values.map((value, index) => {
    const x = (index / (values.length - 1)) * width
    const ratio = clamp(value / max, 0, 1)
    return [x, bottom - ratio * (bottom - top)]
  })
  const line = smoothPath(points)
  const area = `${line} L ${width} ${height} L 0 ${height} Z`

  return (
    <svg
      className={className ? `chart ${className}` : 'chart'}
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      style={{ height }}
      aria-hidden="true"
    >
      {fill ? (
        <>
          <defs>
            <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={color} stopOpacity="0.32" />
              <stop offset="100%" stopColor={color} stopOpacity="0.02" />
            </linearGradient>
          </defs>
          <path d={area} fill={`url(#${gradientId})`} />
        </>
      ) : null}
      <path
        d={line}
        fill="none"
        stroke={color}
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  )
}

export function CoreBars({ cores }: { cores: number[] }): JSX.Element {
  const values = cores.length > 0 ? cores : [0]
  return (
    <div className="cores">
      {values.map((value, index) => (
        <div className="core" key={index}>
          <i style={{ height: `${clamp(value, 2, 100)}%` }} />
        </div>
      ))}
    </div>
  )
}

export function MiniBar({
  percent,
  tone = 'gold',
  width
}: {
  percent: number
  tone?: 'blue' | 'gold' | 'green'
  width?: number | string
}): JSX.Element {
  return (
    <div className={`bar ${tone}`} style={width ? { width } : undefined}>
      <i style={{ width: `${clamp(percent, 0, 100)}%` }} />
    </div>
  )
}
