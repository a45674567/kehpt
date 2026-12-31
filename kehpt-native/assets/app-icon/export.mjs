// Run with Node and Inkscape 1.4 after changing the engraving or either SVG. Release builds
// consume the checked-in renditions without requiring either tool.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const dir = fileURLToPath(new URL('.', import.meta.url));
const windows = [16, 24, 32, 48, 64, 128, 256];
// Use simple outlines for the smallest icons. For larger renditions, clip the
// full-bleed engraving at export time so there is only one platform inset.
const small = readFileSync(dir + 'kehpt.svg');
const symbolic = readFileSync(dir + 'kehpt-symbolic.svg');
const engraving = readFileSync(dir + 'peregrine.png').toString('base64');
const tile = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
    width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs><clipPath id="tile"><rect width="1024" height="1024" rx="224"/></clipPath></defs>
  <image width="1024" height="1024" clip-path="url(#tile)" xlink:href="data:image/png;base64,${engraving}"/>
</svg>`;
function render(name, size, input) {
  execFileSync('inkscape', [
    '--pipe', '--export-area-page', '--export-png-color-mode=RGBA_8',
    '--export-width=' + size, '--export-filename=' + name + '-' + size + '.png',
  ], { cwd: dir, input });
}
for (const size of [...windows, 512, 1024]) {
  render('kehpt', size, size <= 32 ? small : tile);
}
for (const size of [18, 36]) render('kehpt-symbolic', size, symbolic);
writeFileSync(dir + '../../kehpt/ui/favicon.svg', small);

// Windows accepts complete PNGs in the ICO directory. Embed the same bytes
// used in the Linux package, including the alpha channel at small sizes.
const directory = Buffer.alloc(6 + windows.length * 16);
directory.writeUInt16LE(1, 2);
directory.writeUInt16LE(windows.length, 4);
let offset = directory.length;
const frames = windows.map((size, i) => {
  const png = readFileSync(dir + 'kehpt-' + size + '.png');
  const entry = 6 + 16 * i;
  directory[entry] = directory[entry + 1] = size % 256;
  directory.writeUInt16LE(1, entry + 4);
  directory.writeUInt16LE(32, entry + 6);
  directory.writeUInt32LE(png.length, entry + 8);
  directory.writeUInt32LE(offset, entry + 12);
  offset += png.length;
  return png;
});
writeFileSync(dir + 'kehpt.ico', Buffer.concat([directory, ...frames]));
