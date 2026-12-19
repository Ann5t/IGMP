// Use the real SDK compiler and the app's ArkTS logic with simulated OS events.
// No account, permission prompt, file picker, audio output or device is used.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const sdk = process.env.DEVECO_SDK_HOME || 'C:/Program Files/Huawei/DevEco Studio/sdk';
const ts = require(path.join(sdk, 'default/openharmony/ets/build-tools/ets-loader/node_modules/typescript'));

function load(name, kits) {
  const source = fs.readFileSync(path.join(__dirname, 'project/entry/src/main/ets/entryability', name + '.ets'), 'utf8');
  const js = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS }
  }).outputText;
  const exports = {};
  vm.runInNewContext(js, {
    exports, console: { warn() {} },
    require(id) { assert.ok(Object.hasOwn(kits, id), id); return kits[id]; }
  });
  return exports;
}

const flush = () => new Promise(resolve => setImmediate(resolve));
const { app } = JSON.parse(fs.readFileSync(path.join(__dirname, 'project/AppScope/app.json5'), 'utf8'));
assert.equal(app.bundleName, 'dev.igmp.harmony');
const ctx = { abilityInfo: { bundleName: app.bundleName, name: 'EntryAbility' }, filesDir: '/sandbox' };

async function media() {
  const calls = [], warnings = [], controls = {}, keys = [];
  let finish, deny = false;
  const av = {
    on(name, action) { controls[name] = action; },
    async activate() { calls.push('activate'); },
    async setLaunchAbility() {},
    async setAVMetadata(track) { calls.push(track.title); },
    async setAVPlaybackState(s) { calls.push(s.state); },
    async deactivate() { calls.push('deactivate'); },
    async destroy() { calls.push('destroy'); }
  };
  const os = {
    BackgroundMode: { AUDIO_PLAYBACK: 2 },
    async startBackgroundRunning(owner, mode, want) {
      assert.equal(owner, ctx);
      assert.equal(mode, 2);
      assert.equal(want, 'launch');
      calls.push('start');
      if (deny) throw Error('denied');
      return new Promise(resolve => { finish = resolve; });
    },
    async stopBackgroundRunning() { calls.push('stop'); }
  };
  const { Session } = load('Session', {
    '@kit.AbilityKit': { wantAgent: {
      OperationType: {}, WantAgentFlags: {},
      async getWantAgent(req) {
        assert.equal(req.wants[0].bundleName, ctx.abilityInfo.bundleName);
        return 'launch';
      }
    } },
    '@kit.AVSessionKit': { avSession: {
      async createAVSession() { calls.push('created'); return av; },
      PlaybackState: { PLAYBACK_STATE_PLAY: 1, PLAYBACK_STATE_PAUSE: 2,
        PLAYBACK_STATE_STOP: 3, PLAYBACK_STATE_PREPARE: 4 }
    } },
    '@kit.BackgroundTasksKit': { backgroundTaskManager: os },
    'libigmp_harmony.so': { default: { command: k => keys.push(k) } }
  });
  const session = new Session(ctx, w => warnings.push(w));
  const set = phase => session.update({ phase, title: 'Title', artist: 'Artist', zh: true });
  set('idle');
  await flush();
  assert.deepEqual(calls, []);
  set('loading');
  await flush();
  assert.deepEqual(calls, ['created', 'activate', 'Title', 4]);
  set('playing');
  await flush();
  assert.deepEqual(calls.slice(-3), ['Title', 1, 'start']);
  set('paused');
  finish();
  await flush();
  assert.deepEqual(calls.slice(-3), ['stop', 'Title', 2]);
  for (const key of ['play', 'pause', 'playNext', 'stop']) controls[key]();
  assert.deepEqual(keys, [1, 2, 3, 4]);
  set('playing');
  await flush();
  finish();
  await flush();
  set('gap');
  await flush();
  assert.equal(calls.filter(v => v === 'start').length, 2);
  assert.equal(calls.filter(v => v === 'stop').length, 1);
  set('idle');
  await flush();
  assert.deepEqual(calls.slice(-3), ['stop', 3, 'deactivate']);
  assert.deepEqual(warnings, []);
  deny = true;
  set('playing');
  await flush();
  set('gap');
  await flush();
  assert.equal(warnings.length, 1);
  deny = false;
  set('playing');
  await flush();
  assert.equal(calls.at(-1), 'start');
  session.close();
  set('playing');
  finish();
  await flush();
  assert.deepEqual(calls.slice(-2), ['stop', 'destroy']);
  assert.equal(calls.filter(v => v === 'created').length, 1);
}

async function imports() {
  const folder = ctx.filesDir + '/libraries/' + 'a'.repeat(64) + '/imports/test';
  const selected = [], closed = [], published = [], deleted = [];
  const { chooseFiles } = load('Imports', {
    '@kit.CoreFileKit': {
      picker: { DocumentViewPicker: class { async select() { return selected; } } },
      fileUri: { FileUri: class { constructor(uri) { this.name = uri; } } },
      fileIo: {
        OpenMode: { READ_ONLY: 0 },
        async open(fd) { return {fd}; },
        async stat(p) {
          const size = p === 'odd.pcm' ? 3 : p === 'empty.ogg' ? 0 :
            p === 'huge.pcm' ? 30e6 : p.endsWith('cut.pcm.part') ? 6 :
            p.includes('early-0-1.wav') ? 50803244 : p === 'huge.wav' ? 270e6 : 8;
          return { size, isFile: () => true };
        },
        async copyFile(_, temp) { assert.ok(temp.startsWith(folder + '/.')); },
        async close(file) { closed.push(file.fd); },
        async rename(_, dst) {
          if (dst.endsWith('/fail.pcm')) throw Error('storage');
          published.push(dst);
        },
        async unlink(tmp) { assert.ok(tmp.endsWith('.part')); deleted.push(tmp); }
      }
    }
  });
  await assert.rejects(chooseFiles(ctx, folder + '/../test', false), /invalid library/);
  assert.equal(await chooseFiles(ctx, folder, false), '');
  selected.push('../bad.ogg', 'bad.exe', 'odd.pcm', 'empty.ogg', 'huge.pcm', 'cut.pcm',
    'fail.pcm', 'track.pcm', '音乐.ogg', 'early-0-1.wav', 'huge.wav');
  assert.match(await chooseFiles(ctx, folder, true), /已复制 3 个文件，跳过 8 个/);
  assert.deepEqual(published, [folder + '/track.pcm', folder + '/音乐.ogg', folder + '/early-0-1.wav']);
  assert.deepEqual(closed, selected.slice(2));
  assert.equal(deleted.length, 6);
}
Promise.all([media(), imports()]).then(() => {
  console.log('HarmonyOS session races, media keys, task refusal, file validation and recovery OK');
}).catch(e => { console.error(e); process.exitCode = 1; });
