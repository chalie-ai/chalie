import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { Font, woff2 } from 'fonteditor-core';
import type { Plugin } from 'vite';
import { ICONS } from '../src/ui/icons';

const MODULE_ID = 'virtual:icon-font.css';
const RESOLVED_ID = '/__icon-font.css';

const require = createRequire(import.meta.url);

async function subset(): Promise<{ font: Buffer; rules: string[] }> {
  const codepoints: Record<string, number> = JSON.parse(
    await readFile(require.resolve('lucide-static/font/codepoints.json'), 'utf8'),
  );
  const missing = ICONS.filter((name) => !(name in codepoints));
  if (missing.length) throw new Error(`Icons missing from the Lucide font: ${missing.join(', ')}`);
  await woff2.init();
  const font = Font.create(await readFile(require.resolve('lucide-static/font/lucide.ttf')), {
    type: 'ttf',
    subset: ICONS.map((name) => codepoints[name]!),
    hinting: false,
  }).write({ type: 'woff2', toBuffer: true }) as Buffer;
  return {
    font,
    rules: [
      '.icon{display:inline-block;flex-shrink:0;inline-size:1em;block-size:1em;font:normal 400 24px/1 "lucide";-webkit-font-smoothing:antialiased;-moz-osx-font-smoothing:grayscale}',
      '.icon::before{display:block}',
      ...ICONS.map((name) => `.icon-${name}::before{content:"\\${codepoints[name]!.toString(16)}"}`),
    ],
  };
}

export function iconFont(): Plugin {
  let serving = false;
  let built: Promise<{ font: Buffer; rules: string[] }> | undefined;
  return {
    name: 'chalie-icon-font',
    configResolved: (config) => {
      serving = config.command === 'serve';
    },
    resolveId: (id) => (id === MODULE_ID ? RESOLVED_ID : undefined),
    async load(id) {
      if (id !== RESOLVED_ID) return undefined;
      built ??= subset();
      const { font, rules } = await built;
      const src = serving
        ? `data:font/woff2;base64,${font.toString('base64')}`
        : `__VITE_ASSET__${this.emitFile({ type: 'asset', name: 'lucide.woff2', source: font })}__`;
      return [`@font-face{font-family:"lucide";src:url(${src}) format("woff2");font-display:block}`, ...rules].join('\n');
    },
  };
}
