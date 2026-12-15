// Run with Node and Inkscape 1.4 after changing either SVG. Release builds
// consume the checked-in renditions without requiring either tool.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const dir = fileURLToPath(new URL('.', import.meta.url));
const windows = [16, 24, 32, 48, 64, 128, 256];
const sources = [
  ['kehpt', [...windows, 512, 1024]],
  ['kehpt-symbolic', [18, 36]],
];
for (const [name, sizes] of sources) {
  for (const size of sizes) {
    execFileSync('inkscape', [
      name + '.svg', '--export-area-page', '--export-png-color-mode=RGBA_8',
      '--export-width=' + size, '--export-filename=' + name + '-' + size + '.png',
    ], { cwd: dir });
  }
}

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
