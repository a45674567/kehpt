// Test the release engine in a fresh catalogue, using generated local media.
const assert = require('node:assert/strict');
const { execFileSync, spawn } = require('node:child_process');
const { once } = require('node:events');
const fs = require('node:fs');
const { tmpdir } = require('node:os');
const path = require('node:path');
const readline = require('node:readline');
const { chromium } = require('playwright-core');

const app = process.env.KEHPT_BIN || path.resolve(__dirname, '../../target/release/kehpt');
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
  await page.click('#gradients summary');
  // Exercise both editor operations without requiring weights or a runtime in CI.
  // The real Rust backend still validates, renders and scales each returned plane.
  const matte = opacity => {
    const alpha = Buffer.alloc(512 * 352);
    for (let y = 0; y < 352; y++) alpha.fill(opacity, y * 512 + 190, y * 512 + 322);
    return { width: 512, height: 352, zlib: require('node:zlib').deflateSync(alpha).toString('base64') };
  };
  await page.route('**/edit/1/select-subject', route => {
    const fine = route.request().postDataJSON().fine_edges;
    return route.fulfill({json: {matte: matte(fine ? 145 : 255)}});
  });
  await page.route('**/edit/1/refine-matte', route => {
    const data = route.request().postDataJSON();
    assert.equal(data.layer, 0);
    assert.equal(data.gradients[0].shape, 'matte');
    return route.fulfill({json: {matte: matte(145)}});
  });
  await page.click('#select-subject');
  await page.waitForSelector('#refine-matte:enabled');
  const auto = await pixels();
  assert.ok(auto[0][0] < 15 && auto[1][0] > 240);
  assert.ok(await page.isHidden('#redraw'));
  await page.click('#refine-matte');
  await ready();
  assert.ok(Math.abs((await pixels())[1][0] - 145) < 4);
  await page.click('#undo');
  await ready();
  assert.deepEqual(await pixels(), auto);
  await page.click('#undo');
  await ready();
  assert.ok(await page.isHidden('#gradient-tools'));
  await page.check('#auto-fine-edges');
  await page.click('#select-subject');
  await page.waitForSelector('#refine-matte:enabled');
  await ready();
  assert.ok(Math.abs((await pixels())[1][0] - 145) < 4);
  await page.click('#undo');
  await ready();
  assert.ok(await page.isHidden('#gradient-tools'));
  await page.unroute('**/edit/1/select-subject');
  await page.unroute('**/edit/1/refine-matte');
  const mark = async fraction => {
    const r = await page.locator('#photo').boundingBox();
    await page.mouse.click(r.x + r.width / 2 + Math.min(r.width, r.height * 1.5) * fraction, r.y + r.height / 2);
  };
  await page.click('#add-linear');
  await mark(-0.2);
  await page.waitForSelector('#guide:visible');
  await mark(0.2);
  await ready();
  assert.ok((await pixels())[0][0] < 228);
  await page.click('#inspect-gradient');
  await ready();
  const linear = await pixels();
  assert.ok(linear[0].every(c => c > 240) && linear[2].every(c => c < 15));
  await page.click('#invert');
  await ready();
  assert.ok((await pixels())[2].every(c => c > 240));
  await page.click('#add-radial');
  await ready();
  await mark(0);
  await mark(0.25);
  await ready();
  await page.press('#local-sat', 'Home');
  await ready();
  const grey = (await pixels())[1];
  assert.ok(Math.max(...grey) - Math.min(...grey) < 6);
  await page.click('#inspect-gradient');
  await ready();
  const radial = await pixels();
  assert.ok(radial[1].every(c => c > 240) && radial[0].every(c => c < 15));
  await page.click('#remove-gradient');
  await page.click('#undo');
  await ready();
  assert.equal(await page.inputValue('#layer'), '1');
  assert.equal(await page.inputValue('#local-sat'), '-100');
  await page.click('#redraw');
  await mark(0);
  await page.keyboard.press('Escape');
  await page.waitForSelector('#guide', {state:'hidden'});
  await page.click('#inspect-gradient');
  await ready();
  await page.click('#erase');
  await mark(0);
  await ready();
  assert.ok((await pixels())[1].every(c => c < 15));
  await page.click('#undo');
  await ready();
  assert.deepEqual(await pixels(), radial);
  await page.click('#add-brush');
  await ready();
  const r = await page.locator('#photo').boundingBox();
  const cx = r.x + r.width / 2, cy = r.y + r.height / 2;
  const dx = Math.min(r.width, r.height * 1.5) * 0.37;
  await page.mouse.move(cx - dx, cy);
  await page.mouse.down();
  await page.mouse.move(cx + dx, cy, {steps: 16});
  await page.waitForSelector('#ink:visible');
  await page.mouse.up();
  await ready();
  assert.equal(await page.inputValue('#layer'), '2');
  await page.click('#inspect-gradient');
  await ready();
  assert.ok((await pixels()).flat().every(c => c > 240));
  await page.click('#erase');
  await mark(0);
  await ready();
  const brushed = await pixels();
  assert.ok(brushed[0][0] > 240 && brushed[1][0] < 15 && brushed[2][0] > 240);
  await page.click('#undo');
  await ready();
  assert.ok((await pixels())[1][0] > 240);
  await page.click('#redo');
  await ready();
  assert.deepEqual(await pixels(), brushed);
  await page.click('#paint');
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  await page.keyboard.press('Escape');
  await page.mouse.up();
  assert.deepEqual(await pixels(), brushed);
  assert.ok(await page.isHidden('#refine-edges'));
  await page.click('#add-subject');
  await ready();
  assert.match(await page.innerText('#gradient-help'), /inside the subject/);
  await mark(0);
  assert.match(await page.innerText('#gradient-help'), /background/);
  await mark(0.33);
  await ready();
  assert.equal(await page.getAttribute('#inspect-gradient', 'aria-pressed'), 'true');
  assert.equal(await page.getAttribute('#refine-edges', 'aria-pressed'), 'false');
  await page.click('#refine-edges');
  await ready();
  assert.equal(await page.getAttribute('#refine-edges', 'aria-pressed'), 'true');
  await page.click('#undo');
  await ready();
  assert.equal(await page.getAttribute('#refine-edges', 'aria-pressed'), 'false');
  await page.click('#redo');
  await ready();
  await page.click('#sample-pattern');
  await ready();
  assert.equal(await page.getAttribute('#sample-pattern', 'aria-pressed'), 'true');
  await page.click('#refine-edges');
  await ready();
  assert.ok(await page.isHidden('#sample-pattern'));
  await page.click('#undo');
  await ready();
  assert.equal(await page.getAttribute('#sample-pattern', 'aria-pressed'), 'true');
  await page.click('#solid-background');
  await ready();
  assert.equal(await page.getAttribute('#solid-background', 'aria-pressed'), 'true');
  assert.equal(await page.getAttribute('#refine-edges', 'aria-pressed'), 'false');
  assert.ok(await page.isHidden('#sample-pattern'));
  assert.equal(await page.innerText('#local-soft-label'), 'Tolerance');
  const keyed = await pixels();
  assert.ok(keyed[1].every(c => c > 240) && keyed[2].every(c => c < 15));
  await page.click('#undo');
  await ready();
  assert.equal(await page.getAttribute('#sample-pattern', 'aria-pressed'), 'true');
  assert.equal(await page.innerText('#local-soft-label'), 'Feather');
  await page.click('#redo');
  await ready();
  assert.deepEqual(await pixels(), keyed);
  await page.click('#refine-edges');
  await ready();
  assert.equal(await page.getAttribute('#solid-background', 'aria-pressed'), 'false');
  await page.click('#sample-pattern');
  await ready();
  const subject = await pixels();
  assert.ok(subject[1].every(c => c > 240) && subject[2].every(c => c < 15));
  await page.click('#paint');
  await mark(0.33);
  await ready();
  assert.ok((await pixels())[2].every(c => c > 240));
  await page.click('#undo');
  await ready();
  assert.deepEqual(await pixels(), subject);
  await page.click('#invert');
  await ready();
  assert.ok((await pixels())[1].every(c => c < 15));
  await page.click('#inspect-gradient');
  await ready();
  await page.click('#gradients summary');
  const xml = `<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Vibrance="+47" crs:HueAdjustmentBlue="-24" crs:EnableColorAdjustments="False" crs:EnableDetail="False" crs:Sharpness="80"
    crs:ShadowTint="-18" crs:BlueHue="-44" crs:BlueSaturation="33" crs:EnableCalibration="False"
    crs:ColorGradeMidtoneHue="225" crs:ColorGradeMidtoneSat="19" crs:ColorGradeBlending="65">
    <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>90, 110</rdf:li>
    <rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012></rdf:Description></rdf:RDF>`;
  await page.locator('#preset-file').setInputFiles({
    name: 'look.xmp', mimeType: 'application/xml', buffer: Buffer.from(xml)
  });
  await page.click('#preset-apply');
  await ready();
  assert.equal(await page.textContent('#mixer small'), 'Off');
  await page.click('#mixer summary');
  assert.equal(await page.isChecked('#enable_mixer'), false);
  assert.equal(await page.inputValue('#hue_blue'), '-24');
  assert.equal(await page.locator('#mixer [data-panel][inert]').count(), 1);
  await page.check('#enable_mixer');
  await page.click('#undo');
  assert.equal(await page.isChecked('#enable_mixer'), false);
  await page.click('#redo');
  assert.equal(await page.isChecked('#enable_mixer'), true);
  assert.equal(await page.locator('#mixer [data-panel][inert]').count(), 0);
  await page.locator('#swatches').getByRole('button', { name: 'Blue', exact: true }).click();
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
  await page.selectOption('#look', 'mono');
  await ready();
  assert.ok(await page.isHidden('#mixer'));
  assert.ok(await page.isVisible('#bw_blue'));
  await page.press('#bw_blue', 'ArrowLeft');
  assert.equal(await page.inputValue('#bw_blue'), '-1');
  await page.click('#reset-bw');
  assert.equal(await page.inputValue('#bw_blue'), '0');
  await page.selectOption('#look', 'neutral');
  await ready();
  assert.ok(await page.isHidden('#bw-mix'));
  assert.equal(await page.inputValue('#hue_blue'), '-24');
  await page.click('#curves summary');
  await page.click('#next-point');
  assert.equal(await page.inputValue('#point-y'), '110');
  await page.uncheck('#enable_curves');
  assert.equal(await page.textContent('#curve-count'), 'Off');
  await page.check('#enable_curves');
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
  assert.equal(await page.locator('#layer option').count(), 4);
  assert.equal(await page.isChecked('#enable_calibration'), false);
  assert.equal(await page.inputValue('#calibration_tint'), '-18');
  assert.equal(await page.inputValue('#calibration_blue_hue'), '-44');
  assert.equal(await page.inputValue('#calibration_blue_sat'), '33');
  assert.equal(await page.isChecked('#enable_sharpen'), false);
  assert.equal(await page.inputValue('#sharpen'), '80');
  assert.equal(await page.isChecked('#enable_noise'), false);
  assert.equal(await page.isChecked('#enable_curves'), true);
  await page.click('#gradients summary');
  assert.ok(await page.isHidden('#refine-edges'));
  await page.selectOption('#layer', '3');
  assert.ok(await page.isVisible('#refine-edges'));
  assert.equal(await page.getAttribute('#sample-pattern', 'aria-pressed'), 'true');
  assert.equal(await page.getAttribute('#invert', 'aria-pressed'), 'true');
  assert.equal(await page.getAttribute('#refine-edges', 'aria-pressed'), 'true');
  assert.equal(await page.inputValue('#luminance_blue'), '1');
  assert.equal(await page.inputValue('#vibrance'), '47');
  assert.equal(await page.inputValue('#grade_midtone_hue'), '225');
  assert.equal(await page.inputValue('#grade_midtone_sat'), '19');
  assert.equal(await page.inputValue('#grade_blending'), '65');
  await page.click('#curves summary');
  await page.click('#next-point');
  assert.equal(await page.inputValue('#point-y'), '130');
  assert.deepEqual(await pixels(), edited);
  assert.ok(await page.isDisabled('#save'));
  // A snapshot should survive reopening without replacing the current edit.
  await page.selectOption('#layer','0');
  await page.fill('#local-name','Window light');
  await page.press('#local-warmth','End');
  await ready();
  await page.press('#local-tint','Home');
  await ready();
  await page.press('#local-opacity','ArrowLeft');
  await ready();
  await page.selectOption('#scope-area','mask');
  await ready();
  assert.match(await page.textContent('#scope-stats'),/Mask 1 · Mean RGB/);
  await page.focus('#scope-plot');
  await page.keyboard.press('End');
  await ready();
  assert.match(await page.getAttribute('#scope-chart','alt'),/Vectorscope/);
  for(const [width, colorScheme, contrast] of [[390,'light','more'],[1280,'dark','no-preference']]){
    await page.setViewportSize({width,height:820});
    await page.emulateMedia({colorScheme,contrast,reducedMotion:'reduce'});
    await page.locator('#scope-card').scrollIntoViewIfNeeded();
    assert.ok(await page.locator('#scope-card').evaluate(e=>e.scrollWidth<=e.clientWidth));
    assert.ok(await page.locator('#scope-chart').evaluate(e=>e.naturalWidth===256));
    if(process.env.KEHPT_CHECK_DIR)await page.screenshot({path:path.join(process.env.KEHPT_CHECK_DIR,'develop-'+width+'.png')});
  }
  await page.selectOption('#scope-plot','parade');
  await ready();
  assert.match(await page.getAttribute('#scope-chart','alt'),/RGB parade/);
  const baseline=await pixels();
  for(const effect of ['clipping','focus','off']){
    await page.selectOption('#scope-overlay',effect);
    await ready();
    assert.equal(await page.isVisible('#scope-legend'),true);
  }
  assert.deepEqual(await pixels(),baseline);
  await page.click('#snapshots summary');
  await page.fill('#snapshot-name','Window version');
  await page.click('#snapshot');
  await page.waitForSelector('#snapshot-list:visible');
  assert.equal(await page.textContent('#snapshot-choice option'),'Window version');
  page.once('dialog', d => d.accept());
  await page.reload();
  await ready();
  assert.deepEqual(await pixels(),edited);
  await page.click('#snapshots summary');
  await page.click('#recall');
  await ready();
  assert.equal(await page.inputValue('#local-name'),'Window light');
  assert.equal(await page.inputValue('#local-warmth'),'100');
  assert.equal(await page.inputValue('#local-tint'),'-100');
  assert.equal(await page.inputValue('#local-opacity'),'99');
  assert.deepEqual(await pixels(),baseline);
  await page.click('#undo');
  await ready();
  assert.deepEqual(await pixels(),edited);
  page.once('dialog', d => d.accept());
  await page.click('#remove-snapshot');
  await page.waitForSelector('#snapshot-list',{state:'hidden'});
  console.log('Passed masked scopes, preview overlays, local colour and snapshot recall across reload, undo and removal');
  console.log('Passed backdrop selection, subject edge refinement, brush, linear and radial masks, preset, colour mixer, point curve, undo, redo and saved edits');
}

// Generate a second shoot from the editor chart. Only the exposure metadata
// varies, so image similarity cannot distinguish the three captures.
async function brackets(page) {
  const dir = path.join(cwd, 'brackets');
  fs.mkdirSync(dir);
  const jpeg = fs.readFileSync(path.join(cwd, 'shoot', 'studio.jpg'));
  fs.writeFileSync(path.join(dir, 'other.jpg'), jpeg);
  for (const speed of [125, 250, 60]) {
    const tiff = Buffer.alloc(136);
    const entry = (at, tag, type, size, value) => {
      tiff.writeUInt16LE(tag, at);
      tiff.writeUInt16LE(type, at + 2);
      tiff.writeUInt32LE(size, at + 4);
      tiff.writeUInt32LE(value, at + 8);
    };
    tiff.write('II*');
    tiff.writeUInt32LE(8, 4);
    tiff.writeUInt16LE(2, 8);
    entry(10, 272, 2, 7, 38);
    entry(22, 34665, 4, 1, 46);
    tiff.write('Camera', 38);
    tiff.writeUInt16LE(4, 46);
    entry(48, 33434, 5, 1, 100);
    entry(60, 33437, 5, 1, 108);
    entry(72, 34855, 3, 1, 100);
    entry(84, 36867, 2, 20, 116);
    [1, speed, 4, 1].forEach((v, i) => tiff.writeUInt32LE(v, 100 + i * 4));
    tiff.write('2026:03:12 09:10:15', 116);
    const app1 = Buffer.from([255, 216, 255, 225, 0, tiff.length + 8]);
    fs.writeFileSync(path.join(dir, speed + '.jpg'), Buffer.concat([
      app1, Buffer.from('Exif\0\0'), tiff, jpeg.subarray(2)
    ]));
  }
  execFileSync(app, ['cull', 'brackets', '--count', '1', '--no-export', '--protect-brackets'], options);
  await page.goto(await serve('review', 'brackets'));
  await page.click('[data-filter="brackets"]');
  assert.equal(await page.locator('.card').count(), 3);
  await page.locator('.card').first().press('Enter');
  await page.waitForSelector('#lb-reason:visible');
  assert.match(await page.innerText('#lb-reason'), /exposure bracket/);
  await page.keyboard.press('s');
  await page.waitForSelector('#survey.open');
  const labels = await page.locator('.sv-top').allTextContents();
  assert.deepEqual(labels.map(s => s.split(' · ')[1]), ['-1 EV', '0 EV', '+1.06 EV']);
  const requests = [];
  page.on('request', r => {
    if (r.url().includes('/api/detail/')) requests.push(new URL(r.url()).pathname);
  });
  const cropsReady = () => page.waitForFunction(() =>
    [...document.querySelectorAll('.sv-img.detail')].filter(img => img.naturalWidth === 320 && img.naturalHeight === 320).length === 3);
  const first = page.locator('.sv-img').first();
  await page.waitForFunction(() => document.querySelector('.sv-img').naturalWidth > 0);
  await page.click('#detail');
  const tile = await first.boundingBox();
  await page.mouse.click(tile.x + tile.width / 4, tile.y + tile.height / 2);
  await cropsReady();
  assert.equal(requests.length, 3);
  const points = requests.map(url => url.split('/').slice(-2).map(Number));
  assert.ok(points.every(([x, y]) => Math.abs(x - 2500) < 40 && Math.abs(y - 5000) < 40));
  await page.keyboard.press('ArrowRight');
  await Promise.all([page.waitForResponse(r => r.url().includes('/api/rate/') && r.ok()), page.keyboard.press('4')]);
  await page.waitForSelector('.sv-tile.focus .stars[aria-label="4 stars"]');
  assert.equal(requests.length, 3);
  await page.keyboard.press('d');
  await page.waitForSelector('.sv-img:not(.detail)');
  await page.keyboard.press('d');
  await cropsReady();
  assert.equal(requests.length, 6);
  assert.ok(requests.slice(3).every(url => url.endsWith('/5000/5000')));
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('.sv-img').count(), 0);
  console.log('Passed bracket filter, dark-to-light survey, original crops, navigation and rating');
}

async function secondLook(page) {
  fs.mkdirSync(path.join(cwd, 'soft'));
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i',
    'color=c=gray:size=320x240', '-frames:v', '1', 'soft/blank.jpg'], options);
  execFileSync(app, ['cull', 'soft', '--count', '1', '--no-export'], options);
  await page.goto(await serve('review', 'soft'));
  await page.click('[data-filter="attention"]');
  assert.equal(await page.innerText('#stat-attention'), '1');
  assert.equal(await page.innerText('.card-caption'), 'Check focus');
  await page.locator('.card').press('Enter');
  await page.waitForSelector('#lb-reason:visible');
  assert.match(await page.innerText('#lb-reason'), /Low sharpness/);
  await page.keyboard.press('r');
  await page.waitForFunction(() => document.querySelector('#stat-attention').textContent === '0');
  await page.reload();
  await page.waitForSelector('.card-name');
  assert.equal(await page.isVisible('[data-filter="attention"]'), false);
  console.log('Passed Second Look, focus explanation and saved manual decision');
}

// Four-frame bursts on disk. Exercise the real selections and preview endpoints.
async function largeReview(page) {
  const count = 4000;
  const folder = path.join(cwd, 'event');
  fs.mkdirSync(folder);
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=96x72',
    '-frames:v', '1', 'chart.jpg'], options);
  const jpeg = fs.readFileSync(path.join(cwd, 'chart.jpg'));
  for (let i = 0; i < count; i++) {
    const stamp = Math.floor(i / 4) * 10 + i % 4;
    fs.writeFileSync(path.join(folder, String(stamp).padStart(7, '0') + '.jpg'), jpeg);
  }
  const analysis = JSON.parse(execFileSync(app,
    ['cull', 'event', '--target', '25', '--no-export', '--json'], options));
  assert.equal(analysis.shared_scores, count - 1);
  const url = await serve('review', 'event');
  const start = Date.now();
  await page.goto(url);
  await page.waitForSelector('.card:first-child .card-img:not(.loading)');
  const cards = page.locator('#grid > .card');
  assert.equal(await cards.count(), count);
  const images = page.locator('#grid .card-img');
  console.log('Initial grid on 4000 frames', Date.now() - start, 'ms,', await images.count(), 'image elements');
  assert.ok(await images.count() < 200);
  await cards.last().scrollIntoViewIfNeeded();
  await page.waitForSelector('.card:last-child .card-img:not(.loading)');
  await page.waitForFunction(() => !document.querySelector('.card:first-child .card-img'));
  const name = await cards.last().locator('.card-name').innerText();
  await cards.last().press('Enter');
  await page.waitForSelector('#lightbox.open');
  assert.equal(await page.innerText('#lb-name'), name);
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('Escape');
  await page.waitForSelector('#grid .card:nth-last-child(2):focus .card-name');
  await page.click('[data-filter="kept"]');
  await page.waitForSelector('#grid .card:first-child .card-name');
  assert.equal(await cards.count(), count / 4);
  assert.ok(await images.count() < 200);
  await cards.first().hover();
  await cards.first().locator('.reject-btn').click();
  await page.waitForFunction(n => document.querySelectorAll('#grid .card').length === n, count / 4 - 1);
  assert.ok(!(await page.locator('#lightbox').isVisible()));
  await page.selectOption('#brush', '5');
  await cards.first().click();
  await page.waitForSelector('#grid .card:first-child .stars[aria-label="5 stars"]');
  assert.ok(!(await page.locator('#lightbox').isVisible()));
  console.log('Passed large grid scrolling, keyboard return, filtering, quick reject and rating brush');
}

async function compareCopies(page) {
  const dir = path.join(cwd, 'copies');
  fs.mkdirSync(dir);
  const jpeg = fs.readFileSync(path.join(cwd, 'shoot/studio.jpg'));
  const annotated = Buffer.concat([jpeg.subarray(0, 2), Buffer.from([255, 254, 0, 4, 79, 75]), jpeg.subarray(2)]);
  fs.writeFileSync(path.join(dir, 'a.jpg'), jpeg);
  fs.writeFileSync(path.join(dir, 'b.jpg'), annotated);
  execFileSync(app, ['library', 'scan', 'copies', '--name', 'Copies', '--depth', 'deep'], options);
  fs.renameSync(dir, dir + '-offline');
  const base = await serve('library', 'browse');
  await page.goto(base);
  await page.click('[aria-label="Find similar copies"]');
  await page.click('#compare');
  await page.waitForSelector('[data-overlay]');
  assert.match(await page.locator('article').first().innerText(), /Same preview pixels/i);
  await page.locator('[data-overlay]').first().click();
  await page.waitForFunction(() => [...document.querySelectorAll('#stage img')].every(im => im.naturalWidth));
  await page.locator('#stage input').press('ArrowRight');
  assert.equal(await page.locator('#stage input').inputValue(), '51');
  await page.keyboard.press('Escape');
  assert.ok(!await page.locator('#overlay').isVisible());
  const dismiss = page.locator('[data-review="dismiss"]');
  await dismiss.press('Space');
  await page.click('#undo');
  await dismiss.click();
  await page.getByRole('link', { name: /Dismissed.*1/ }).click();
  await page.reload();
  await page.click('[data-review="restore"]');
  await page.waitForSelector('[data-review="restore"]', { state: 'detached' });
  await page.click('nav a[href="/"]');
  await page.click('a[href="/people"]');
  await page.waitForSelector('h1');
  assert.deepEqual(fs.readFileSync(path.join(dir + '-offline', 'b.jpg')), annotated);
  console.log('Passed offline duplicate comparison, keyboard wipe, dismiss, undo, restore and People navigation');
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

async function proofFavourites(page) {
  const run = args => JSON.parse(execFileSync(app, ['project', ...args], options));
  const folder = path.join(cwd, 'client-shoot');
  fs.mkdirSync(folder);
  for (const color of ['blue', 'orange']) {
    execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'color=c=' + color + ':s=480x320',
      '-frames:v', '1', 'client-shoot/' + color + '.jpg'], options);
  }
  const args = ['deliver', 'client-shoot', 'Proofs', '--all', '--proof', 'Sam & Robin'];
  const check = run(args);
  const result = run([...args, '--write', '--expect', check.plan]);
  // Supply only the generated public files, without starting a web server.
  const url = 'http://127.0.0.1/kehpt-proof/';
  await page.route(url + '*', route => {
    const name = new URL(route.request().url()).pathname.split('/').pop();
    if (!/^(index\.html|photo-\d{6}\.jpg)$/.test(name)) return route.abort();
    return route.fulfill({ path: path.join(cwd, 'Proofs', name) });
  });
  await page.setViewportSize({ width: 412, height: 814 });
  await page.goto(url + 'index.html');
  assert.equal(await page.locator('h1').innerText(), 'Sam & Robin');
  await page.getByRole('button', { name: 'Favourite photograph 2', exact: true }).click();
  await page.setViewportSize({ width: 1280, height: 820 });
  await page.getByRole('button', { name: 'Favourite photograph 1', exact: true }).click();
  await page.reload();
  assert.equal(await page.locator('.pick[aria-pressed=true]').count(), 2);
  const download = page.waitForEvent('download');
  await page.click('#save');
  const file = path.join(cwd, 'returned.json');
  await (await download).saveAs(file);
  assert.deepEqual(JSON.parse(fs.readFileSync(file)), {
    gallery_id: result.gallery, favourites: ['photo-000002.jpg', 'photo-000001.jpg']
  });
  const review = run(['deliver', 'client-shoot', 'Picks', '--favourites', 'returned.json']);
  assert.deepEqual(review.returned.map(item => item.path), ['orange.jpg', 'blue.jpg']);
  console.log('PASS client selection order across reload, download and return');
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
    await brackets(page);
    await secondLook(page);
    await largeReview(page);
    await compareCopies(page);
    await playback(page);
    await proofFavourites(page);
    assert.deepEqual(failures, []);
  } finally {
    for (const server of servers) server.kill();
    await browser?.close();
    fs.rmSync(cwd, { recursive: true, force: true });
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
