import test from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { createHash } from 'node:crypto'
import * as fs from 'node:fs'
import { join } from 'node:path'
import { plan } from './read.mjs'

const hash = b => createHash('sha256').update(b).digest('hex')
const seal = body => Buffer.from(body + 'seal\t' + hash(body) + '\n')
const id = n => 'urn:uuid:bcf7d120-0cc1-4042-bbc2-' + String(n).padStart(12,'0')
function fixture(t) {
  const dir = fs.mkdtempSync(fileURLToPath(new URL('./.test-',import.meta.url)))
  t.after(() => fs.rmSync(dir,{recursive:true}))
  // Launch by absolute Node path without exposing Git or other external tools.
  const env = {PATH: join(dir,'no-executables')}
  const run = (tool,...args) => spawnSync(process.execPath,
    [fileURLToPath(new URL('./' + tool + '.mjs',import.meta.url)), ...args], {cwd:dir,encoding:'utf8',env})
  return {dir, run}
}

function body(version = '0.5') {
  // Reverse declaration order and include forward references.
  const rows = ['Open Media List ' + version]
  function file(n, role, size, ...extra) {
    rows.push('copy\t'+id(n+10), 'file\t'+id(n), n===1?'store\tpackage':'store\tshelf',
      'key\tdata/'+n,'end','file\t'+id(n),'path\tdata/'+n,'role\t'+role,'size\t'+size,
      'mime\tapplication/octet-stream','sha256\t'+hash(String(n)), 'name\tImage 🎥',
      'asset\t'+id(6),...extra,'end')
  }
  file(1,'edit',2,'coverage\tunknown','discovery\tmanual','alternative\t'+id(4),
    'requires\t'+id(2),'requires\t'+id(3))
  file(2,'proxy',1,'derivedFrom\t'+id(4),'requires\t'+id(3))
  file(3,'sidecar','18446744073709551615','unresolved\tcredits')
  file(4,'original',5)
  rows.push('asset\t'+id(6),'name\tFootage','x-org.example.tag\tText','end',
    'project\t'+id(7),'name\tReview','revision\t'+id(8),'description\tExample',
    'published\t2026-12-17T09:00:00Z','license\tPrivate','recovery\tAsk sender','end','')
  return rows.join('\n')
}

test('strict version recognition, identical 0.3, 0.4 and 0.5 plans with no Git in PATH', t => {
  const {dir,run} = fixture(t)
  const read = version => {
    fs.writeFileSync(join(dir,'demo.ml'), seal(body(version)))
    return run('read','demo.ml','data/1')
  }
  const previous = read('0.3')
  const current = read('0.5')
  assert.deepEqual(JSON.parse(current.stdout), JSON.parse(read('0.4').stdout))
  assert.equal(previous.status,2,previous.stderr)
  assert.equal(current.status,2,current.stderr)
  assert.deepEqual(JSON.parse(current.stdout), JSON.parse(previous.stdout))
  for (const version of ['0.2','0.6','0.30','0.40','0.4 ',' 0.4','0.3\r']) {
    const result = read(version)
    assert.equal(result.status,1,version)
    assert.match(result.stderr,/Expected Open Media List/)
  }
})

test('only requirements counted, inactive candidate and lineage skipped', t => {
  const {dir,run} = fixture(t)
  const bytes = seal(body())
  fs.writeFileSync(join(dir,'demo.ml'),bytes)
  const out = run('read','demo.ml','data/1')
  assert.equal(out.status,2,out.stderr)
  assert.deepEqual(JSON.parse(out.stdout), {
    projectId:id(7),revision:id(8),selected:[id(1),id(2),id(3)],
    totalBytes:'18446744073709551618',externalBytes:'18446744073709551616',
    declaredCoverageComplete:false,unresolved:['credits'],incompleteEdits:[{path:'data/1',coverage:'unknown'}]
  })
  assert.equal(run('read','demo.ml','data/4').status,0)
  assert.equal(run('read','demo.ml','4').status,1)
  assert.equal(plan(bytes).selected.length,4)
})

test('reject seal corruption, framing defects and resealed invalid records', () => {
  const raw = body()
  const broken = seal(raw)
  broken[4] ^= 1
  assert.throws(() => plan(broken),/seal/)
  for (const invalid of [
    '\ufeff'+raw, raw.replace('\n','\r\n'), raw+'\n',
    raw.replace('Footage','\ufeff\u0085'), raw.replace('Footage','A\nname\tB'),
    raw.replace('data/3','../other'), raw.replace('18446744073709551615','18446744073709551616'),
    raw.replace('manual','mixed'), raw.replace('credits','A\nrequires\t'+id(1)),
    raw.replace('alternative\t'+id(4),'alternative\t'+id(2)),
    raw.replace('2026-12-17','2026-02-29')
  ]) assert.throws(() => plan(seal(invalid)))
})

test('writer hashes multi-chunk media, refuses symlinks and existing outputs', t => {
  const {dir,run} = fixture(t)
  const media = Buffer.alloc(800123,0xff)
  fs.writeFileSync(join(dir,'clip.mov'),media)
  fs.symlinkSync('clip.mov',join(dir,'link.mov'))
  assert.equal(run('create','link.mov','one.ml').status,1)
  const result = run('create','clip.mov','one.ml')
  assert.equal(result.status,0,result.stderr)
  const bytes = fs.readFileSync(join(dir,'one.ml'))
  assert.ok(bytes.toString('utf8').startsWith('Open Media List 0.5\n'))
  assert.equal(plan(bytes,'data/clip.mov').externalBytes,String(media.length))
  assert.ok(bytes.includes('sha256\t'+hash(media)+'\n'))
  assert.ok(bytes.includes('store\tshelf\nkey\tclip.mov\n'))
  assert.equal(run('create','clip.mov','one.ml').status,1)
  assert.deepEqual(fs.readFileSync(join(dir,'one.ml')),bytes)
})
