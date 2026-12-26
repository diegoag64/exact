import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { suiteBrowser } from '../../tools/browser/launch.mjs';

// The undeclared fixtures on main, by relative path and file contents.
const original = {
  'small-release': '3c90dfb9578290375e6a69782db63b9f72d6e55c9f1267dad1cab2a6d9dd6d38',
  'small-dev': 'ec29ba3fd1587dcdeb38d1cb12f44ac9558070d68958b6850e9a83694a161bff',
  'tx-release': 'cadbfde738545ed3b64561e739adacc6a06575b898082d09521e8049a2760f4b',
  'tx-dev': 'b995c486fc5e3c9a87644a4a9809890153dcee72a568e22214af643b9cc870bf',
  'routed-release': 'cc7eba4d8abf88c7fe5927c3b1127545a05d0ba35097b3756f9bcb0e9fc3bc65',
  'routed-dev': '715bbe6747905e0113765a30d6b75801f63e33f8c552db390a3522b889bb7ec0',
};

function files(out) {
  const paths = readdirSync(out, {recursive: true}).filter(p => statSync(join(out, p)).isFile());
  return paths.map(p => p.replaceAll('\\', '/')).sort().map(p => [p, readFileSync(join(out, p), 'utf8')]);
}

function literal(field) {
  return '"' + field.split('').map(c => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0')).join('') + '"';
}

// A deferred script's filename is the hash of its contents, so its place in the list changes with the field.
function byRole(site) {
  const texts = new Map();
  for (const [path, text] of site) {
    const role = path.replace(/^regions\/[^/]+\.js$/, 'regions/script.js');
    texts.set(role, (texts.get(role) ?? '') + text);
  }
  return [...texts];
}

function checkFields(site, baseline, field) {
  const count = (s, needle) => s.split(needle).length - 1;
  assert.equal(site.length, baseline.length);
  site = byRole(site);
  baseline = byRole(baseline);
  let tables = 0;
  for (const [i, [path, text]] of site.entries()) {
    const [name, plain] = baseline[i];
    assert.equal(path, name);
    // HTML already contains closing script tags. Runtime hooks can also occur in their own right.
    const expected = count(text, 'const refusalFields=');
    const check = sample => {
      assert.equal(count(sample, field), count(plain, field), path + ' ' + field);
      assert.equal(count(sample, literal(field)), expected, path + ' ' + field);
    };
    check(text);
    if (field === 'error' && expected) {
      assert.throws(() => check(text.replace(literal(field), '"error"')), assert.AssertionError);
    }
    tables += expected;
  }
  assert(tables > 0);
}

function refusal(field) {
  if (!field.startsWith('/')) return {[field || 'reason']: 'x'};
  return field.slice(1).split('/').reduceRight((value, key) => ({[key]: value}), 'x');
}

const {browser} = await suiteBrowser();
async function observe(out, field) {
  const page = await browser.newPage();
  const errors = [], requests = [];
  page.on('pageerror', e => errors.push(e.message));
  await page.route('https://app.example/**', route => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({path: join(out, path === '/' ? 'index.html' : path)});
  });
  await page.route('https://delivery.example/**', route => {
    requests.push([route.request().method(), route.request().url()]);
    return route.fulfill({status: 404, headers: {'Access-Control-Allow-Origin': '*'}, json: refusal(field)});
  });
  await page.goto('https://app.example/');
  await page.waitForFunction(() => document.querySelector('[data-testid=why]')?.innerText === 'x|x');
  assert.deepEqual(errors, []);
  assert.deepEqual(requests, [['GET', 'https://delivery.example/inventory']]);
  await page.context().close();
}

try {
  let baseline;
  for (const {build, out, field} of JSON.parse(readFileSync(process.argv[2]))) {
    const site = files(out);
    if (!field) {
      baseline = site;
      const hash = createHash('sha256');
      for (const [name, text] of site) hash.update(name + '\0').update(text);
      assert.equal(hash.digest('hex'), original[build], build);
    } else {
      checkFields(site, baseline, field);
    }
    await observe(out, field);
    console.log(build, JSON.stringify(field), site.length, '1 GET, x|x');
  }
} finally {
  await browser.close();
}
