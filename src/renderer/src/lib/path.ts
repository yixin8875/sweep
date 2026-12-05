export type Platform = 'windows' | 'macos' | 'linux' | string

export interface Crumb {
  label: string
  path: string
  root: boolean
}

export function isWindowsPlatform(platform: Platform): boolean {
  return platform === 'windows' || platform === 'win32'
}

/** Parent of the current path, or '' when there is nothing above it. */
export function parentPath(path: string, platform: Platform): string {
  if (!path) return ''
  if (isWindowsPlatform(platform)) {
    if (/^[A-Za-z]:[\\/]?$/.test(path)) return ''
    const trimmed = path.replace(/[\\/]+$/, '')
    const index = Math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/'))
    if (index < 0) return ''
    const parent = trimmed.slice(0, index)
    if (/^[A-Za-z]:$/.test(parent)) return `${parent}\\`
    return parent
  }
  if (path === '/') return ''
  const trimmed = path.replace(/\/+$/, '')
  const index = trimmed.lastIndexOf('/')
  if (index <= 0) return '/'
  return trimmed.slice(0, index)
}

/** Join a directory and a child name with the platform separator. */
export function joinPath(parent: string, name: string, platform: Platform): string {
  if (!parent) return name
  if (isWindowsPlatform(platform)) {
    if (/^[A-Za-z]:[\\/]?$/.test(parent)) return `${parent.slice(0, 2)}\\${name}`
    return `${parent.replace(/[\\/]+$/, '')}\\${name}`
  }
  if (parent === '/') return `/${name}`
  return `${parent.replace(/\/+$/, '')}/${name}`
}

/**
 * Turn an absolute path into clickable crumbs. Windows handles drive letters
 * and UNC shares; macOS/Linux starts at "/".
 */
export function buildCrumbs(path: string, platform: Platform): Crumb[] {
  const value = path.trim()
  if (!value) return []

  if (isWindowsPlatform(platform)) {
    if (value.startsWith('\\\\')) {
      const parts = value.split(/[\\/]+/).filter(Boolean)
      if (parts.length < 2) return []
      const rootPath = `\\\\${parts[0]}\\${parts[1]}`
      const crumbs: Crumb[] = [{ label: rootPath, path: rootPath, root: true }]
      let prefix = rootPath
      for (const part of parts.slice(2)) {
        prefix = `${prefix}\\${part}`
        crumbs.push({ label: part, path: prefix, root: false })
      }
      return crumbs
    }
    const parts = value.split(/[\\/]+/).filter(Boolean)
    if (parts.length === 0) return []
    const crumbs: Crumb[] = []
    let prefix = ''
    for (const part of parts) {
      if (/^[A-Za-z]:$/.test(part)) {
        prefix = `${part}\\`
        crumbs.push({ label: part, path: prefix, root: true })
      } else {
        prefix = prefix ? `${prefix.replace(/[\\/]+$/, '')}\\${part}` : part
        crumbs.push({ label: part, path: prefix, root: false })
      }
    }
    return crumbs
  }

  const parts = value.split('/').filter(Boolean)
  if (parts.length === 0) {
    return value.startsWith('/') ? [{ label: '/', path: '/', root: true }] : []
  }
  const crumbs: Crumb[] = [{ label: '/', path: '/', root: true }]
  let prefix = ''
  for (const part of parts) {
    prefix = `${prefix}/${part}`
    crumbs.push({ label: part, path: prefix, root: false })
  }
  return crumbs
}
