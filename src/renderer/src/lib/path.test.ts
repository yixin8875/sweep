import { describe, expect, it } from 'vitest'
import { buildCrumbs, joinPath, parentPath } from './path'

describe('parentPath', () => {
  it('walks Windows paths', () => {
    expect(parentPath('C:\\Users\\me\\Docs', 'windows')).toBe('C:\\Users\\me')
    expect(parentPath('C:\\Users', 'windows')).toBe('C:\\')
    expect(parentPath('C:\\', 'windows')).toBe('')
  })

  it('walks POSIX paths', () => {
    expect(parentPath('/Users/me/Docs', 'macos')).toBe('/Users/me')
    expect(parentPath('/Users', 'macos')).toBe('/')
    expect(parentPath('/', 'macos')).toBe('')
  })
})

describe('joinPath', () => {
  it('joins with the platform separator', () => {
    expect(joinPath('C:\\', 'Users', 'windows')).toBe('C:\\Users')
    expect(joinPath('/', 'Users', 'macos')).toBe('/Users')
    expect(joinPath('/Users', 'me', 'macos')).toBe('/Users/me')
  })

  it('returns the child when there is no parent', () => {
    expect(joinPath('', 'Users', 'windows')).toBe('Users')
  })
})

describe('buildCrumbs', () => {
  it('builds Windows drive crumbs', () => {
    expect(buildCrumbs('C:\\Users\\me', 'windows')).toEqual([
      { label: 'C:', path: 'C:\\', root: true },
      { label: 'Users', path: 'C:\\Users', root: false },
      { label: 'me', path: 'C:\\Users\\me', root: false }
    ])
  })

  it('builds UNC crumbs', () => {
    expect(buildCrumbs('\\\\server\\share\\dir', 'windows')).toEqual([
      { label: '\\\\server\\share', path: '\\\\server\\share', root: true },
      { label: 'dir', path: '\\\\server\\share\\dir', root: false }
    ])
  })

  it('builds POSIX crumbs', () => {
    expect(buildCrumbs('/Users/me', 'macos')).toEqual([
      { label: '/', path: '/', root: true },
      { label: 'Users', path: '/Users', root: false },
      { label: 'me', path: '/Users/me', root: false }
    ])
  })

  it('returns nothing for an empty path', () => {
    expect(buildCrumbs('   ', 'windows')).toEqual([])
  })
})
