// Regenerates the Stash icon assets from the SVG masters in this folder.
//
// Requires Node.js and the `sharp` package:
//   npm install sharp
//   node assets/icon/generate-icons.mjs
//
// Production outputs:
//   assets/icon/stash.ico            16, 24, 32, 48, 64, 128, 256
//   assets/icon/stash-tray.ico       16, 20, 24, 32, 40, 48, 64 (transparent tray cut)
//   assets/icon/png/stash-*.png      16 ... 1024
//   assets/icon/png/stash-tray-*.png 16 ... 256
//   docs/icon/stash-icon-preview.png review sheet (light and dark backgrounds)
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');
const assetDir = path.join(root, 'assets', 'icon');
const pngDir = path.join(assetDir, 'png');
const docsDir = path.join(root, 'docs', 'icon');
fs.mkdirSync(pngDir, { recursive: true });
fs.mkdirSync(docsDir, { recursive: true });

const master = fs.readFileSync(path.join(assetDir, 'stash-icon.svg'));
const cut = fs.readFileSync(path.join(assetDir, 'stash-icon-16px.svg'));
const tray = fs.readFileSync(path.join(assetDir, 'stash-tray.svg'));

const appSizes = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
const traySizes = [16, 20, 24, 32, 40, 48, 64, 256];

for (const size of appSizes) {
  const source = size <= 24 ? cut : master;
  await sharp(source, { density: Math.max(72, Math.round((72 * size) / 256)) })
    .resize(size, size)
    .png()
    .toFile(path.join(pngDir, `stash-${size}.png`));
}
for (const size of traySizes) {
  await sharp(tray, { density: Math.max(72, Math.round((72 * size) / 256)) })
    .resize(size, size)
    .png()
    .toFile(path.join(pngDir, `stash-tray-${size}.png`));
}

function packIco(frames, outPath) {
  const blobs = frames.map((size) => [size, fs.readFileSync(path.join(pngDir, `stash-${size}.png`))]);
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(blobs.length, 4);
  let offset = 6 + 16 * blobs.length;
  const entries = blobs.map(([size, data]) => {
    const entry = Buffer.alloc(16);
    entry.writeUInt8(size >= 256 ? 0 : size, 0);
    entry.writeUInt8(size >= 256 ? 0 : size, 1);
    entry.writeUInt8(0, 2);
    entry.writeUInt8(0, 3);
    entry.writeUInt16LE(1, 4);
    entry.writeUInt16LE(32, 6);
    entry.writeUInt32LE(data.length, 8);
    entry.writeUInt32LE(offset, 12);
    offset += data.length;
    return entry;
  });
  fs.writeFileSync(
    outPath,
    Buffer.concat([header, ...entries, ...blobs.map(([, data]) => data)]),
  );
}

packIco([16, 24, 32, 48, 64, 128, 256], path.join(assetDir, 'stash.ico'));

function packTrayIco(frames, outPath) {
  const blobs = frames.map((size) => [
    size,
    fs.readFileSync(path.join(pngDir, `stash-tray-${size}.png`)),
  ]);
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(blobs.length, 4);
  let offset = 6 + 16 * blobs.length;
  const entries = blobs.map(([size, data]) => {
    const entry = Buffer.alloc(16);
    entry.writeUInt8(size >= 256 ? 0 : size, 0);
    entry.writeUInt8(size >= 256 ? 0 : size, 1);
    entry.writeUInt8(0, 2);
    entry.writeUInt8(0, 3);
    entry.writeUInt16LE(1, 4);
    entry.writeUInt16LE(32, 6);
    entry.writeUInt32LE(data.length, 8);
    entry.writeUInt32LE(offset, 12);
    offset += data.length;
    return entry;
  });
  fs.writeFileSync(
    outPath,
    Buffer.concat([header, ...entries, ...blobs.map(([, data]) => data)]),
  );
}

packTrayIco([16, 20, 24, 32, 40, 48, 64], path.join(assetDir, 'stash-tray.ico'));

// Installer wizard artwork --------------------------------------------------
// Large sidebar image at 164:314 aspect ratio (rendered at 2x for high DPI).
const icon512 = fs.readFileSync(path.join(pngDir, 'stash-512.png')).toString('base64');
const wizardLarge = `<svg xmlns="http://www.w3.org/2000/svg" width="328" height="628" viewBox="0 0 328 628">
  <defs>
    <clipPath id="tile"><rect width="328" height="628"/></clipPath>
  </defs>
  <rect width="328" height="628" fill="#1E2127"/>
  <g clip-path="url(#tile)" stroke="#2B2F38" stroke-width="2.5" fill="none">
    <path d="M0 52 H328 M0 104 H328 M0 156 H328 M0 208 H328 M0 260 H328 M0 312 H328 M0 364 H328 M0 416 H328 M0 468 H328 M0 520 H328 M0 572 H328"/>
  </g>
  <image href="data:image/png;base64,${icon512}" x="96" y="86" width="136" height="136"/>
  <text x="164" y="294" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="46" font-weight="700" fill="#F6F1E6">Stash</text>
  <text x="164" y="326" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="16" fill="#B4B8C1">Instant scratchpad</text>
  <rect x="78" y="520" width="172" height="44" rx="12" fill="#2B2F38" stroke="#3B404C" stroke-width="1.5"/>
  <text x="164" y="548" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="15" font-weight="600" fill="#F6F1E6">Ctrl + Space</text>
  <text x="164" y="588" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="13" fill="#8F95A3">Open anywhere</text>
</svg>`;
await sharp(Buffer.from(wizardLarge), { density: 72 })
  .png()
  .toFile(path.join(assetDir, 'wizard-large.png'));

// Review sheet -------------------------------------------------------------
const W = 1320;
const H = 760;
const composites = [];
async function png(file) {
  return sharp(path.join(pngDir, file)).png().toBuffer();
}
async function place(file, left, top, width, height, nearest = false) {
  let img = sharp(path.join(pngDir, file));
  if (width || height) {
    img = img.resize(width, height, { kernel: nearest ? 'nearest' : 'lanczos3' });
  }
  composites.push({ input: await img.png().toBuffer(), left, top });
}
for (const bg of [0, 1]) {
  const y = bg === 0 ? 0 : 360;
  // App icon ladder on each background.
  let x = 46;
  for (const [size, shown] of [
    [256, 180],
    [128, 96],
    [64, 64],
    [48, 48],
    [32, 32],
    [24, 24],
    [16, 16],
  ]) {
    await place(`stash-${size}.png`, x, y + 96 + Math.floor((180 - shown) / 2), shown, shown);
    x += shown + 34;
  }
  // Enlarged 16 px cut and tray cut for inspection.
  await place('stash-16.png', 815, y + 86, 128, 128, true);
  await place('stash-tray-16.png', 1000, y + 86, 128, 128, true);
  await place('stash-tray-24.png', 1170, y + 110, 96, 96, true);
}
const sheet = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}">
  <rect width="${W}" height="${H}" fill="#f4f3f1"/>
  <rect y="360" width="${W}" height="400" fill="#121316"/>
  <text x="46" y="44" font-family="Segoe UI, sans-serif" font-size="22" font-weight="700" fill="#1f2125">Stash application icon</text>
  <text x="46" y="72" font-family="Segoe UI, sans-serif" font-size="15" fill="#5d616a">256 / 128 / 64 / 48 / 32 / 24 / 16 px on light</text>
  <text x="815" y="62" font-family="Segoe UI, sans-serif" font-size="13" font-weight="600" fill="#5d616a">16 px cut (enlarged)</text>
  <text x="1000" y="62" font-family="Segoe UI, sans-serif" font-size="13" font-weight="600" fill="#5d616a">tray 16 px</text>
  <text x="1170" y="62" font-family="Segoe UI, sans-serif" font-size="13" font-weight="600" fill="#5d616a">tray 24 px</text>
  <text x="46" y="404" font-family="Segoe UI, sans-serif" font-size="22" font-weight="700" fill="#f2f3f5">Stash application icon</text>
  <text x="46" y="432" font-family="Segoe UI, sans-serif" font-size="15" fill="#b4b8c1">256 / 128 / 64 / 48 / 32 / 24 / 16 px on dark</text>
  <text x="815" y="422" font-family="Segoe UI, sans-serif" font-size="13" font-weight="600" fill="#b4b8c1">16 px cut (enlarged)</text>
  <text x="1000" y="422" font-family="Segoe UI, sans-serif" font-size="13" font-weight="600" fill="#b4b8c1">tray 16 px</text>
  <text x="1170" y="422" font-family="Segoe UI, sans-serif" font-size="13" font-weight="600" fill="#b4b8c1">tray 24 px</text>
</svg>`;
const base = await sharp(Buffer.from(sheet), { density: 72 }).png().toBuffer();
await sharp(base)
  .composite(composites)
  .png()
  .toFile(path.join(docsDir, 'stash-icon-preview.png'));

console.log('Generated Stash icons and preview sheet.');
