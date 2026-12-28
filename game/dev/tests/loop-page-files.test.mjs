import { afterEach, describe, expect, test } from 'bun:test';
import { existsSync, mkdirSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { dev } from '../loop.mjs';
import { makeTemps } from './loop-doubles.mjs';

const { makeTemp, makeFakeGame, clear } = makeTemps();

afterEach(clear);

describe('page files in an output directory (LLP 1229)', () => {
  test('web dev publishes each edit to a page file in an output directory once, whatever name the page gives it', async () => {
    const game = makeFakeGame();
    const dist = join(game.dir, 'dist');
    mkdirSync(dist);
    // The declared entry is this file only on a volume that ignores case.
    writeFileSync(join(dist, 'index.html'), 'other');
    const entry = join(dist, existsSync(join(dist, 'Index.html')) ? 'index.html' : 'Index.html');
    const app = join(dist, 'app.js');
    writeFileSync(entry, 'entry');
    writeFileSync(app, 'initial');
    symlinkSync('dist', join(game.dir, 'public'));
    writeFileSync(join(game.dir, 'page.mjs'), "export default { html: 'dist/Index.html', files: ['./public/app.js'] };");
    const replace = (file, text) => {
      writeFileSync(file + '.next', text);
      renameSync(file + '.next', file);
    };
    // Bun reports two changes to one file within a millisecond as one, so no edit follows one of the same file.
    const edits = [
      () => writeFileSync(entry, 'edited entry'),
      () => writeFileSync(app, 'edited'),
      () => replace(entry, 'replaced entry'),
      () => replace(app, 'replaced'),
    ];
    const stopped = Promise.withResolvers();
    const timeout = setTimeout(() => stopped.reject(new Error(`missed a page edit after ${JSON.stringify(served)}`)), 10_000);
    let url, probe;
    const served = [];
    try {
      await dev(game, ['--port', '0'], {
        env: { EXACT_GAME_DEV_CACHE: makeTemp('exact-page-watch-') },
        stopped: stopped.promise,
        compileWasm: async ({ snapshotDir }) => ({ ok: true, artifactPath: join(snapshotDir, 'src/lib.rs') }),
        generateSchema: async () => ({ ok: true, schemaSource: 'export {};' }),
        output: {
          error: message => stopped.reject(new Error(message)),
          async log(line) {
            url ??= line.match(/serving (.+)/)?.[1];
            if (!line.includes(' ready ')) return;
            const text = async path => (await (await fetch(url + path)).text()).split('\n')[0];
            served.push([await text('/'), await text('/public/app.js')]);
            // A recursive watch has no ready event. Confirm it sees this file
            // before making the single edits whose publication we check.
            if (served.length === 1) probe = setInterval(() => writeFileSync(app, 'first'), 50);
            else {
              clearInterval(probe);
              const edit = edits.shift();
              if (edit) edit();
              else stopped.resolve();
            }
          },
        },
      });
      expect(served).toEqual([
        ['entry', 'initial'], ['entry', 'first'], ['edited entry', 'first'], ['edited entry', 'edited'],
        ['replaced entry', 'edited'], ['replaced entry', 'replaced'],
      ]);
    } finally {
      clearInterval(probe);
      clearTimeout(timeout);
    }
  }, 15_000);

  test('web dev follows a page file when a directory or a link on its way is replaced in an output directory', async () => {
    const game = makeFakeGame();
    const at = name => join(game.dir, name);
    for (const version of ['v1', 'v2', 'v3']) {
      mkdirSync(at(`dist/${version}`), { recursive: true });
      writeFileSync(at(`dist/${version}/app.js`), version);
    }
    symlinkSync('v1', at('dist/current'));
    symlinkSync('dist/current', at('public'));
    writeFileSync(at('page.mjs'), "export default { files: ['public/app.js'] };");
    const edits = [
      () => {
        symlinkSync('v2', at('dist/next'));
        renameSync(at('dist/next'), at('dist/current'));
      },
      () => {
        renameSync(at('dist/v2'), at('dist/old'));
        renameSync(at('dist/v3'), at('dist/v2'));
      },
    ];
    const stopped = Promise.withResolvers();
    const timeout = setTimeout(() => stopped.reject(new Error(`missed a replacement after ${served}`)), 5_000);
    let url, probe;
    const served = [];
    try {
      await dev(game, ['--port', '0'], {
        env: { EXACT_GAME_DEV_CACHE: makeTemp('exact-page-links-') },
        stopped: stopped.promise,
        compileWasm: async ({ snapshotDir }) => ({ ok: true, artifactPath: join(snapshotDir, 'src/lib.rs') }),
        generateSchema: async () => ({ ok: true, schemaSource: 'export {};' }),
        output: {
          error() {}, // Between its two steps, a replacement leaves the page without its file.
          async log(line) {
            url ??= line.match(/serving (.+)/)?.[1];
            if (!line.includes(' ready ')) return;
            const text = await (await fetch(url + '/public/app.js')).text();
            const first = !served.length;
            if (served.at(-1) !== text) served.push(text);
            if (first) {
              probe = setInterval(() => writeFileSync(at('src/lib.rs'), 'edited'), 50);
              return;
            }
            clearInterval(probe);
            if (text === 'v3') stopped.resolve();
            else edits.splice(0, 1)[0]?.();
          },
        },
      });
      expect(served).toEqual(['v1', 'v2', 'v3']);
    } finally {
      clearInterval(probe);
      clearTimeout(timeout);
    }
  }, 15_000);

  test('web dev reports a deleted page file in a linked output directory when the game has no HTML of its own', async () => {
    const game = makeFakeGame();
    const app = join(game.dir, 'dist/app.js');
    mkdirSync(join(game.dir, 'dist'));
    writeFileSync(app, 'app');
    symlinkSync('dist', join(game.dir, 'public'));
    writeFileSync(join(game.dir, 'page.mjs'), "export default { files: ['public/app.js'] };");
    const stopped = Promise.withResolvers();
    const timeout = setTimeout(() => stopped.reject(new Error('missed the deletion')), 5_000);
    let probe;
    const errors = [];
    try {
      await dev(game, ['--port', '0'], {
        env: { EXACT_GAME_DEV_CACHE: makeTemp('exact-page-delete-') },
        stopped: stopped.promise,
        compileWasm: async ({ snapshotDir }) => ({ ok: true, artifactPath: join(snapshotDir, 'src/lib.rs') }),
        generateSchema: async () => ({ ok: true, schemaSource: 'export {};' }),
        output: {
          error(message) {
            errors.push(message);
            stopped.resolve();
          },
          log(line) {
            if (!line.includes(' ready ')) return;
            // Confirm the watch with a source file: an event in dist would record where the page file is.
            if (!probe) probe = setInterval(() => writeFileSync(join(game.dir, 'src/lib.rs'), 'edited'), 50);
            else {
              clearInterval(probe);
              rmSync(app);
            }
          },
        },
      });
      expect(errors).toEqual([expect.stringContaining('Missing page file public/app.js')]);
    } finally {
      clearInterval(probe);
      clearTimeout(timeout);
    }
  }, 15_000);
});
