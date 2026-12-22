import { createHash, randomUUID } from 'node:crypto'
import * as fs from 'node:fs'
import { basename, resolve } from 'node:path'
import { check, checkParents, regular, portable, parseList, digest, header } from './wire.mjs'

function describe(input) {
  const name = basename(input)
  check(portable(name), 'Expected portable basename')
  const {size, sha256} = regular(input, (fd, expected) => {
    const hash = createHash('sha256')
    const buffer = Buffer.allocUnsafe(256 * 1024)
    let total = 0n, n
    while ((n = fs.readSync(fd, buffer, 0, buffer.length, null))) {
      total += BigInt(n)
      hash.update(buffer.subarray(0,n))
    }
    check(total === expected, 'Unexpected length')
    return {size: String(total), sha256: hash.digest('hex')}
  })
  const id = () => 'urn:uuid:' + randomUUID()
  let body = header
  function record(kind, fields) {
    const ref = id()
    body += kind + '\t' + ref + '\n'
    for (const [k,v] of Object.entries(fields)) body += k + '\t' + v + '\n'
    body += 'end\n'
    return ref
  }
  record('project', {
    name, description: 'Single external source', license: 'No rights granted by this list.',
    published: new Date().toISOString().slice(0,19) + 'Z', revision: id(),
    recovery: 'Obtain access separately from the sender. Map shelf to the authorised source folder.'
  })
  const asset = record('asset', {name})
  const file = record('file', {asset, name, path:'data/' + name, mime:'application/octet-stream',
    size, sha256, role:'original'})
  record('copy', {file, store:'shelf', key:name})
  const bytes = Buffer.from(body + 'seal\t' + digest(body) + '\n')
  parseList(bytes)
  return bytes
}

try {
  check(process.argv.length === 4, 'Usage: node node/create.mjs INPUT NEW.ml')
  const dest = resolve(process.argv[3])
  checkParents(dest)
  const bytes = describe(resolve(process.argv[2]))
  fs.writeFileSync(dest, bytes, {flag:'wx', mode:0o600})
  check(regular(dest, fd => fs.readFileSync(fd)).equals(bytes), 'Manifest write mismatch')
} catch (error) {
  console.error(error.message)
  process.exitCode = 1
}
