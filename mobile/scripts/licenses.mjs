// Writes src/licenses.json (git-ignored) for the app's licenses page: every
// npm package it depends on, with its license files, plus the CocoaPods',
// once `pod install` has listed them. Run by npm's postinstall and the
// Podfile, so the page always matches what's installed.
//
// {"texts": ["…"], "packages": [{"name", "version", "license", "url", "texts": [0]}]}
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const PODS = join(ROOT, 'ios/Pods/Target Support Files/Pods-QupleMobile/Pods-QupleMobile-acknowledgements.plist');

const texts = [];
const index = new Map();
const addText = text => {
  text = text.replace(/\r\n/g, '\n').trim();
  if (!index.has(text)) index.set(text, texts.push(text) - 1);
  return index.get(text);
};
const packages = new Map();

const lock = JSON.parse(readFileSync(join(ROOT, 'package-lock.json'), 'utf8')).packages;
for (const [path, info] of Object.entries(lock)) {
  const dir = join(ROOT, path);
  if (!path || info.dev || info.link || !existsSync(join(dir, 'package.json'))) continue;
  const pkg = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
  const files = readdirSync(dir)
    .filter(f => /^(licen[sc]e|copying|notice|unlicense)/i.test(f) && statSync(join(dir, f)).isFile())
    .sort();
  const license = typeof pkg.license === 'string' ? pkg.license : pkg.license?.type ?? info.license ?? '';
  packages.set(`${pkg.name}@${pkg.version}`, {
    name: pkg.name,
    version: pkg.version,
    license,
    url: pkg.homepage || `https://www.npmjs.com/package/${pkg.name}`,
    texts: files.map(f => addText(readFileSync(join(dir, f), 'utf8'))),
  });
}

/** CocoaPods' list: <dict> per pod, with its Title, License and FooterText. */
export function parsePods(plist) {
  const unescape = s =>
    s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&amp;/g, '&');
  const pods = [];
  for (const [, dict] of plist.matchAll(/<dict>([^]*?)<\/dict>/g)) {
    const get = key => unescape(dict.match(new RegExp(`<key>${key}</key>\\s*<string>([^]*?)</string>`))?.[1] ?? '');
    if (get('Title') && get('License') && get('FooterText')) {
      pods.push({ name: get('Title'), license: get('License'), text: get('FooterText') });
    }
  }
  return pods;
}
if (existsSync(PODS)) {
  for (const pod of parsePods(readFileSync(PODS, 'utf8'))) {
    packages.set(`pod ${pod.name}`, {
      name: pod.name,
      version: '',
      license: pod.license,
      url: `https://cocoapods.org/pods/${pod.name}`,
      texts: [addText(pod.text)],
    });
  }
}

// The Jitsi SDK, among others, says Apache-2.0 but has no copy of it, and the
// license asks for one.
const apache = texts.findIndex(t => /^Apache License\s+Version 2\.0/.test(t) && t.includes('END OF TERMS'));
if (apache < 0) throw new Error('no copy of the Apache License found');
for (const p of packages.values()) if (!p.texts.length && p.license === 'Apache-2.0') p.texts = [apache];

const sorted = [...packages.values()].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
writeFileSync(join(ROOT, 'src/licenses.json'), JSON.stringify({ texts, packages: sorted }));
console.log(`licenses: ${sorted.length} packages, ${texts.length} texts`);
