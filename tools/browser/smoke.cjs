// Test the release engine in a fresh catalogue, using generated local media.
const assert = require('node:assert/strict');
const { execFileSync, spawn } = require('node:child_process');
const { once } = require('node:events');
const fs = require('node:fs');
const { tmpdir } = require('node:os');
const path = require('node:path');
const readline = require('node:readline');
const { chromium } = require('playwright-core');

const app = path.resolve(__dirname, '../../target/release/kehpt');
const cwd = fs.mkdtempSync(path.join(tmpdir(), 'kehpt-browser-'));
const options = {
  cwd,
  env: {
    PATH: process.env.PATH, HOME: cwd, KEHPT_CATALOG: path.join(cwd, 'catalog'),
    KEHPT_CONFIG: path.join(cwd, 'config.json'), KEHPT_FACE_BACKEND: 'haar'
  }
};
const servers = [];
async function serve(...args) {
  const child = spawn(app, [...args, '--port', '0', '--no-browser'], options);
  servers.push(child);
  const lines = readline.createInterface({ input: child.stderr });
  const [line] = await once(lines, 'line', { signal: AbortSignal.timeout(10000) });
  assert.match(line, /^Open http:\/\/127\.0\.0\.1:\d+\//);
  return line.split(' ')[1];
}

async function editor(page) {
  fs.mkdirSync(path.join(cwd, 'shoot'));
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i',
    'color=c=blue:size=1200x800,drawbox=x=490:y=0:w=240:h=800:color=green:t=fill',
    '-frames:v', '1', 'shoot/studio.jpg'], options);
  execFileSync(app, ['cull', 'shoot', '--no-export'], options);
  const base = await serve('review', 'shoot');
  await page.goto(new URL('/edit/1', base).href);
  const ready = () => page.waitForSelector('#sample-bg:enabled', { state: 'attached' });
  const pixels = () => page.evaluate(() => {
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    ctx.drawImage(document.getElementById('photo'), 0, 0, 120, 80);
    return [20, 60, 100].map(x => Array.from(ctx.getImageData(x, 40, 1, 1).data).slice(0, 3));
  });
  await ready();
  await page.click('#backdrop summary');
  await page.fill('#bg-colour', '#ff0000');
  await page.click('#sample-bg');
  const box = await page.locator('#photo').boundingBox();
  await page.mouse.click(box.x + box.width / 2 - Math.min(box.width, box.height * 1.5) * 0.3,
    box.y + box.height / 2);
  await ready();
  const [left, middle, right] = await pixels();
  assert.ok(left[0] > 240 && middle[1] > 100 && right[2] > 240);
  await page.click('#show-bg');
  await ready();
  const mask = await pixels();
  assert.ok(mask[0].every(x => x > 240) && mask[2].every(x => x < 15));
  await page.click('#show-bg');
  await ready();
  const xml = `<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="+47" crs:HueAdjustmentBlue="-24">
    <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>90, 110</rdf:li>
    <rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012></rdf:Description></rdf:RDF>`;
  await page.locator('#preset-file').setInputFiles({
    name: 'look.xmp', mimeType: 'application/xml', buffer: Buffer.from(xml)
  });
  await page.click('#preset-apply');
  await page.click('#mixer summary');
  await page.click('[data-band="Blue"]');
  assert.equal(await page.inputValue('#vibrance'), '47');
  assert.equal(await page.inputValue('#hue_blue'), '-24');
  await page.focus('#luminance_blue');
  await page.keyboard.press('ArrowRight');
  assert.equal(await page.inputValue('#luminance_blue'), '1');
  await page.click('#reset-colour');
  assert.equal(await page.inputValue('#hue_blue'), '0');
  await page.click('#undo');
  assert.equal(await page.inputValue('#hue_blue'), '-24');
  await page.click('#mixer summary');
  await page.click('#curves summary');
  await page.click('#next-point');
  assert.equal(await page.inputValue('#point-y'), '110');
  await page.fill('#point-y', '130');
  await page.press('#point-y', 'Tab');
  await page.click('#undo');
  assert.equal(await page.inputValue('#point-y'), '110');
  await page.click('#redo');
  await ready();
  const edited = await pixels();
  await Promise.all([page.waitForResponse(r => r.url().endsWith('/save') && r.ok()), page.click('#save')]);
  await page.reload();
  await ready();
  assert.equal(await page.inputValue('#luminance_blue'), '1');
  assert.equal(await page.inputValue('#vibrance'), '47');
  await page.click('#curves summary');
  await page.click('#next-point');
  assert.equal(await page.inputValue('#point-y'), '130');
  assert.deepEqual(await pixels(), edited);
  assert.ok(await page.isDisabled('#save'));
  console.log('Passed backdrop selection, mask, preset, colour mixer, point curve, undo, redo and saved edits');
}

async function playback(page) {
  fs.mkdirSync(path.join(cwd, 'drive'));
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=320x240:rate=12:duration=24',
    '-f', 'lavfi', '-i', 'sine=frequency=450:duration=24', '-c:v', 'mpeg4', '-c:a', 'pcm_s16le',
    'drive/local sample.mkv'], options);
  execFileSync(app, ['library', 'scan', 'drive', '--name', 'Video', '--depth', 'light'], options);
  const base = await serve('library', 'browse');
  const sections = [];
  page.on('request', r => {
    if (r.url().startsWith(base + 'review/')) sections.push(r.postDataJSON().start);
  });
  await page.goto(base);
  await page.click('[data-review]');
  const ready = () => page.waitForFunction(() => document.querySelector('#review video').readyState >= 2);
  await ready();
  await page.check('#continuous');
  await page.evaluate(async () => {
    const video = document.querySelector('#review video');
    video.muted = true;
    video.currentTime = video.duration - 0.5;
    await video.play();
  });
  await page.waitForFunction(() => {
    const video = document.querySelector('#review video');
    return document.querySelector('#clip-start').value === '20' && !video.paused && video.currentTime > 0.05;
  });
  assert.deepEqual(sections, [0, 20]);
  assert.ok(await page.isDisabled('#clip-next'));
  await page.uncheck('#continuous');
  await page.setViewportSize({ width: 380, height: 740 });
  await page.fill('#clip-start', '21');
  await page.click('#clip-form .primary');
  await ready();
  assert.ok(await page.evaluate(() => {
    const dialog = document.getElementById('review');
    const duration = dialog.querySelector('video').duration;
    return duration > 2.5 && duration < 3.5 && dialog.scrollWidth <= dialog.clientWidth;
  }));
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('#review video').hasAttribute('src'));
  console.log('Passed playback across sections, seeking, narrow layout and closing the player');
}

async function main() {
  let browser;
  try {
    browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || '/usr/bin/google-chrome' });
    const page = await browser.newPage({ viewport: { width: 1280, height: 820 }, reducedMotion: 'reduce' });
    page.setDefaultTimeout(15000);
    const failures = [];
    page.on('pageerror', error => failures.push(error.message));
    page.on('response', r => { if (r.status() >= 400) failures.push([r.url(), r.status()]); });
    await page.route(/^https?:/, route => {
      const url = new URL(route.request().url());
      if (url.hostname === '127.0.0.1') return route.continue();
      failures.push('Unexpected connection to ' + url.hostname);
      return route.abort();
    });
    await editor(page);
    await playback(page);
    assert.deepEqual(failures, []);
  } finally {
    for (const server of servers) server.kill();
    await browser?.close();
    fs.rmSync(cwd, { recursive: true, force: true });
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
