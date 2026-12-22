import * as fs from 'node:fs'
import { pathToFileURL } from 'node:url'
import { check, regular, parseList, limit } from './wire.mjs'

export function plan(bytes, path) {
  const {project, records, files, embedded} = parseList(bytes)
  const selected = new Set(files.filter(f => path === undefined || path === f.path).map(f => f.id))
  check(selected.size, 'Unknown path')
  const unresolved = new Set(), incompleteEdits = []
  let total = 0n, external = 0n
  // Set iteration visits appended entries and counts a shared dependency once.
  for (const id of selected) {
    const f = records.get(id)
    total += BigInt(f.size)
    if (!embedded.has(id)) external += BigInt(f.size)
    if (f.role === 'edit' && f.coverage !== 'complete')
      incompleteEdits.push({path: f.path, coverage: f.coverage})
    for (const label of f.unresolved ?? []) unresolved.add(label)
    for (const target of f.requires ?? []) selected.add(target)
  }
  incompleteEdits.sort((a,b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0)
  return {
    projectId: project.id, revision: project.revision, selected: [...selected].sort(),
    totalBytes: String(total), externalBytes: String(external),
    declaredCoverageComplete: !unresolved.size && !incompleteEdits.length,
    unresolved: [...unresolved].sort(), incompleteEdits
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const args = process.argv.slice(2)
    check(args.length === 1 || args.length === 2, 'Usage: node node/read.mjs FILE.ml [data/cut.otio]')
    const bytes = regular(args[0], (fd, size) => {
      check(size <= limit, 'Manifest exceeds 16 MiB')
      return fs.readFileSync(fd)
    })
    const result = plan(bytes, args[1])
    console.log(JSON.stringify(result,null,2))
    if (!result.declaredCoverageComplete) process.exitCode = 2
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
