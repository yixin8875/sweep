import { describe, expect, it } from 'vitest'
import {
  formatBytes,
  formatPercent,
  formatRate,
  pressureLabel,
  shortCpuModel,
  smartLabel
} from './format'

describe('formatBytes', () => {
  it('handles empty and small values', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(null)).toBe('0 B')
    expect(formatBytes(512)).toBe('512 B')
  })

  it('scales units', () => {
    expect(formatBytes(1536)).toBe('1.5 KB')
    expect(formatBytes(1024 ** 3)).toBe('1 GB')
    expect(formatBytes(1024 ** 4)).toBe('1 TB')
  })
})

describe('formatRate', () => {
  it('uses KB/s below one megabyte', () => {
    expect(formatRate(0)).toBe('0 KB/s')
    expect(formatRate(0.5)).toBe('512 KB/s')
  })

  it('uses MB/s above one megabyte', () => {
    expect(formatRate(2.25)).toBe('2.3 MB/s')
  })
})

describe('formatPercent', () => {
  it('keeps one decimal below ten percent', () => {
    expect(formatPercent(9.94)).toBe('9.9')
    expect(formatPercent(42.6)).toBe('43')
  })

  it('treats invalid values as zero', () => {
    expect(formatPercent(-3)).toBe('0')
    expect(formatPercent(Number.NaN)).toBe('0')
  })
})

describe('labels', () => {
  it('maps SMART states', () => {
    expect(smartLabel('Verified')).toBe('SMART 正常')
    expect(smartLabel('FAILED')).toBe('SMART 预警')
    expect(smartLabel('Unknown')).toBe('SMART Unknown')
    expect(smartLabel('')).toBe('')
  })

  it('maps memory pressure', () => {
    expect(pressureLabel(90)).toBe('压力较高')
    expect(pressureLabel(75)).toBe('压力偏高')
    expect(pressureLabel(10)).toBe('压力正常')
  })

  it('shortens common CPU names', () => {
    expect(shortCpuModel('Intel(R) Core(TM) i7-12700H CPU @ 2.30GHz')).toBe('i7-12700H')
  })
})
