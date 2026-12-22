// Native Open Media List 0.5. Read only the manifest, never a locator.
import { createHash } from 'node:crypto'
import * as fs from 'node:fs'
import { dirname, parse, resolve, sep, join } from 'node:path'

export const limit = 16 * 1024 * 1024
export const header = 'Open Media List 0.5\n'
const supported = [header, 'Open Media List 0.4\n', 'Open Media List 0.3\n']
const rules = {
  project: 'name description license published revision parent* recovery',
  asset: 'name',
  file: 'asset name path mime size sha256 sha512? role sourcePath? requires* alternative* derivedFrom* coverage? discovery? method? unresolved*',
  copy: 'file store key version? domain?',
  event: 'copy at outcome agent'
}
const layouts = new Map(Object.entries(rules).map(([kind, fields]) => [kind,
  new Map(fields.split(' ').map(k => [k.replace(/[?*]$/, ''), k.at(-1)]))]))
const uuid = /^urn:uuid:[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
const extension = /^x-[a-z0-9-]+(?:\.[a-z0-9-]+){2,}$/
const alias = /^[a-z][a-z0-9-]{0,62}$/
export function check(condition, message) {
  if (!condition) throw new Error(message)
}

export function checkParents(path) {
  const parent = dirname(resolve(path))
  let dir = parse(parent).root
  for (const part of parent.slice(dir.length).split(sep).filter(Boolean)) {
    dir = join(dir, part)
    check(fs.lstatSync(dir).isDirectory(), 'Unsafe parent directory')
  }
}

export function regular(path, read) {
  path = resolve(path)
  checkParents(path)
  const before = fs.lstatSync(path, {bigint: true})
  check(before.isFile(), 'Expected regular file')
  const { O_RDONLY, O_NOFOLLOW, O_NONBLOCK } = fs.constants
  const fd = fs.openSync(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
  try {
    const stat = fs.fstatSync(fd, {bigint: true})
    check(stat.isFile() && before.ino === stat.ino && before.dev === stat.dev, 'Changed file')
    const result = read(fd, stat.size)
    check(fs.fstatSync(fd, {bigint: true}).ctimeNs === stat.ctimeNs, 'Changed input')
    return result
  } finally { fs.closeSync(fd) }
}

export function portable(path) {
  return path.length <= 1024 && path.split('/').every(s =>
    /^[a-zA-Z0-9_~-][a-zA-Z0-9_~.-]{0,199}$/.test(s) && !s.endsWith('.') &&
    !/^(con|aux|prn|nul|lpt[1-9]|com[1-9])(\.|$)/i.test(s))
}

export const digest = bytes => createHash('sha256').update(bytes).digest('hex')

export function parseList(bytes) {
  check(bytes.length <= limit && bytes.length > 70, 'Invalid length or 16 MiB limit exceeded')
  const body = bytes.subarray(0, -70)
  check(body.at(-1) === 10 && bytes.subarray(-70).equals(Buffer.from('seal\t' + digest(body) + '\n')), 'Invalid seal')
  const text = new TextDecoder('utf-8', {fatal: true, ignoreBOM: true}).decode(body)
  const prefix = supported.find(candidate => text.startsWith(candidate))
  check(prefix, 'Expected Open Media List 0.5, 0.4 or 0.3')
  const records = new Map()
  let current, layout, lineNumber = 1
  for (let start = prefix.length, end; start < text.length; start = end + 1) {
    end = text.indexOf('\n', start)
    const line = text.slice(start,end)
    check(++lineNumber <= 250000, 'Too many lines')
    if (current && line === 'end') {
      for (const [key, mode] of layout) {
        if (mode !== '?' && mode !== '*') check(Object.hasOwn(current,key), 'Missing ' + key)
      }
      current = undefined
      continue
    }
    const [key, value, extra] = line.split('\t', 3)
    check(extra === undefined && value && /[^\p{White_Space}\ufeff]/u.test(value) &&
      !/[\x00-\x1f\x7f]/u.test(value), 'Invalid line ' + lineNumber)
    if (!current) {
      layout = layouts.get(key)
      check(layout && uuid.test(value) && !records.has(value), 'Invalid or duplicate record at line ' + lineNumber)
      current = {kind: key, id: value}
      records.set(value, current)
    } else if (layout.get(key) === '*') {
      const set = current[key] ??= new Set()
      check(!set.has(value), 'Duplicate ' + key)
      set.add(value)
    } else {
      check((layout.has(key) || extension.test(key)) && !Object.hasOwn(current,key),
        'Unknown or duplicate field at line ' + lineNumber)
      current[key] = value
    }
  }
  check(!current, 'Missing end')
  return inspect(records)
}

function utc(value) {
  return /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(value) && !value.startsWith('0000') &&
    Number.isFinite(Date.parse(value)) && new Date(value).toISOString() === value.slice(0,-1) + '.000Z'
}

function validateFile(f, records) {
  check(portable(f.path) && f.path.startsWith('data/'), 'Invalid path')
  check(/^[a-z0-9][a-z0-9!#$&^_.+-]*\/[a-z0-9][a-z0-9!#$&^_.+-]*$/.test(f.mime), 'Invalid MIME')
  check(/^(0|[1-9][0-9]{0,19})$/.test(f.size) && BigInt(f.size) < 2n ** 64n, 'Invalid size')
  check(/^[a-f0-9]{64}$/.test(f.sha256) && (!f.sha512 || /^[a-f0-9]{128}$/.test(f.sha512)), 'Invalid digest')
  check(['original','proxy','preview','derivative','edit','sidecar','document'].includes(f.role), 'Invalid role')
  for (const field of ['requires','derivedFrom','alternative']) {
    for (const id of f[field] ?? []) check(id !== f.id && records.get(id)?.kind === 'file', 'Invalid ' + field)
  }
  for (const id of f.alternative ?? []) check(!f.requires?.has(id), 'Alternative is required')
  check(['proxy','preview','derivative'].includes(f.role) === !!f.derivedFrom, 'Invalid lineage')
  if (['proxy','preview'].includes(f.role)) {
    const source = records.get(f.derivedFrom.values().next().value)
    check(f.derivedFrom.size === 1 && source.asset === f.asset &&
      ['original','derivative'].includes(source.role), 'Invalid proxy or preview source')
  }
  if (f.role === 'edit') {
    check(['complete','partial','unknown'].includes(f.coverage), 'Invalid coverage')
    if (f.coverage === 'complete') check(f.requires && !f.unresolved, 'Invalid complete edit')
    if (f.coverage === 'partial') check(f.unresolved, 'Missing unresolved label')
    check(['manual','scan','mixed','unspecified'].includes(f.discovery), 'Invalid discovery')
    check(['scan','mixed'].includes(f.discovery) === !!f.method, 'Invalid method')
  } else check(!f.coverage && !f.discovery && !f.method && !f.alternative, 'Unexpected edit fields')
}

function inspect(records) {
  const ofKind = kind => [...records.values()].filter(r => r.kind === kind)
  const projects = ofKind('project'), assets = ofKind('asset'), files = ofKind('file')
  check(projects.length === 1 && assets.length, 'Expected one project and at least one asset')
  const project = projects[0]
  check(utc(project.published), 'Invalid publication time')
  const ids = new Set(records.keys())
  for (const id of [project.revision, ...project.parent ?? []]) {
    check(uuid.test(id) && !ids.has(id), 'Invalid or duplicate revision')
    ids.add(id)
  }

  const owned = new Set(), paths = new Set(), incoming = new Map(files.map(f => [f.id, 0]))
  const edges = f => [...f.requires ?? [], ...f.derivedFrom ?? []]
  for (const f of files) {
    check(records.get(f.asset)?.kind === 'asset', 'Invalid asset')
    owned.add(f.asset)
    validateFile(f, records)
    paths.add(f.path.toLowerCase())
    for (const target of edges(f)) incoming.set(target, incoming.get(target) + 1)
  }
  check(owned.size === assets.length && paths.size === files.length, 'Empty asset or duplicate path')
  for (const path of paths) {
    for (let i = path.indexOf('/'); i >= 0; i = path.indexOf('/', i + 1))
      check(!paths.has(path.slice(0,i)), 'Path prefix conflict')
  }
  const ready = files.filter(f => incoming.get(f.id) === 0)
  let count = 0
  while (ready.length) {
    count++
    for (const id of edges(ready.pop())) {
      incoming.set(id, incoming.get(id) - 1)
      if (!incoming.get(id)) ready.push(records.get(id))
    }
  }
  check(count === files.length, 'Dependency cycle')

  const held = new Set(), embedded = new Set(), claims = new Map()
  for (const c of ofKind('copy')) {
    const f = records.get(c.file)
    check(f?.kind === 'file' && alias.test(c.store) && portable(c.key), 'Invalid copy')
    check((!c.version || /^[a-zA-Z0-9._~+-]{1,256}$/.test(c.version)) &&
      (!c.domain || alias.test(c.domain)), 'Invalid version or domain')
    held.add(f.id)
    if (c.store === 'package') {
      check(!embedded.has(f.id) && c.key === f.path && !c.version, 'Invalid package copy')
      embedded.add(f.id)
    }
    const tuple = [c.store, c.key, c.version].join('\t')
    const claim = claims.get(tuple)
    if (claim) check(f.size === claim.size && f.sha256 === claim.sha256 &&
      (!f.sha512 || !claim.sha512 || f.sha512 === claim.sha512), 'Conflicting copy claims')
    if (!claim || f.sha512) claims.set(tuple,f)
  }
  check(held.size === files.length, 'File without copy')
  for (const e of ofKind('event')) {
    check(records.get(e.copy)?.kind === 'copy' && utc(e.at) && e.at <= project.published &&
      ['verified','mismatch','missing','unreachable'].includes(e.outcome), 'Invalid event')
  }
  return {records, project, files, embedded}
}
