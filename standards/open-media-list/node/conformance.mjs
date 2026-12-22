// Run the shared cases through the same standalone reader CLI as a user.
// An invalid fixture must fail parsing even when no selection was requested.
import { deepStrictEqual, equal, ok } from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { limit, parseList, portable, regular } from './wire.mjs'

const root = fileURLToPath(new URL('../conformance/',import.meta.url))
const reader = fileURLToPath(new URL('./read.mjs',import.meta.url))

function normalise(plan) {
  return {...plan, selected:[...plan.selected].sort(), unresolved:[...plan.unresolved].sort()}
}

function runCase(entry) {
  ok(typeof entry.file === 'string' && portable(entry.file), 'Invalid fixture path')
  const file = join(root,entry.file)
  const bytes = regular(file, (fd,size) => {
    ok(size <= limit,'Case exceeds the reader resource limit')
    return readFileSync(fd)
  })
  equal(typeof entry.valid,'boolean')
  ok(entry.select === null || typeof entry.select === 'string')
  const args = [reader,file]
  if (entry.select !== null) args.push(entry.select)
  const run = spawnSync(process.execPath,args,{
    env:{PATH:join(root,'cases.json')}, cwd:root, encoding:'utf8', timeout:10000, maxBuffer:16*1024*1024
  })
  if (run.error) throw run.error
  if (!entry.valid) {
    equal(run.status,1,'Invalid list should return exit 1')
    equal(run.stdout,'','Unexpected output on invalid list')
    // A bad selection or missing file cannot stand in for rejection by the parser.
    let rejected = false
    try { parseList(bytes) } catch (error) {
      if (error.name !== 'Error' && error.code !== 'ERR_ENCODING_INVALID_ENCODED_DATA') throw error
      rejected = true
    }
    ok(rejected,'Parser accepted an invalid list')
  } else {
    equal(run.status,entry.plan.declaredCoverageComplete ? 0 : 2,run.stderr || 'Incorrect exit code')
    deepStrictEqual(normalise(JSON.parse(run.stdout)),normalise(entry.plan))
  }
  return {id:entry.id, pass:true, exit:run.status}
}

try {
  const {suite,cases} = JSON.parse(readFileSync(join(root,'cases.json'),'utf8'))
  ok(typeof suite === 'string' && Array.isArray(cases) && cases.length,'Missing suite or cases')
  const ids = new Set()
  const results = cases.map(entry => {
    ok(typeof entry.id === 'string' && entry.id && !ids.has(entry.id),'Missing or duplicate case ID')
    ids.add(entry.id)
    try { return runCase(entry) }
    catch (error) { return {id:entry.id, pass:false, error:error.message} }
  })
  const passed = results.filter(r => r.pass).length
  console.log(JSON.stringify({suite, reader:'Node', total:results.length, passed,
    failed:results.length-passed, results},null,2))
  if (passed !== results.length) process.exitCode = 1
} catch (error) {
  console.log(JSON.stringify({error:error.message}))
  process.exitCode = 1
}
