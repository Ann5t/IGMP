// Use the real SDK compiler and the app's ArkTS logic with simulated OS events.
// No account, permission prompt, file picker, audio output or device is used.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const sdk = process.env.DEVECO_SDK_HOME || 'C:/Program Files/Huawei/DevEco Studio/sdk';
const ts = require(path.join(sdk, 'default/openharmony/ets/build-tools/ets-loader/node_modules/typescript'));

function load(name, kits, globals = {}) {
  const source = fs.readFileSync(path.join(__dirname, 'project/entry/src/main/ets/entryability', name + '.ets'), 'utf8');
  const js = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2020, module: ts.ModuleKind.CommonJS }
  }).outputText;
  const exports = {};
  vm.runInNewContext(js, {
    exports, console: { warn() {} }, ...globals,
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
async function display() {
  const calls = [], frames = new Map(), handlers = new Map(), margins = [];
  let rotated = false, ready = false, available = true;
  const win = {
    async setWindowLayoutFullScreen(on) { assert.equal(on, true); if (!available) throw Error(); },
    async setWindowSystemBarProperties(bars) { calls.push(bars.statusBarColor, bars.navigationBarColor); },
    setWindowBackgroundColor() {},
    on(event, fn) { handlers.set(event, fn); },
    off(event, fn) { assert.equal(handlers.get(event), fn); handlers.delete(event); },
    getUIContext() { assert.ok(ready); return { vp2px: n => 3 * n }; },
    getWindowAvoidArea(type) {
      return {
        leftRect: { width: rotated && type === 1 ? 96 : 0 },
        rightRect: { width: 0 },
        topRect: { height: rotated ? 0 : [108, 96, 0][type] },
        bottomRect: { height: type === 2 ? 36 : 0 }
      };
    }
  };
  const stage = { getMainWindowSync: () => win, async loadContent() { ready = true; } };
  const { default: Ability } = load('EntryAbility', {
    '@kit.ArkUI': { window: { AvoidAreaType: {
      TYPE_SYSTEM: 0, TYPE_CUTOUT: 1, TYPE_NAVIGATION_INDICATOR: 2
    } } },
    '@kit.AbilityKit': { UIAbility: class {} },
    '@kit.LocalizationKit': {}, './Session': {}, './Imports': {},
    'libigmp_harmony.so': { default: {
      insets: (...v) => margins.push(v), command: n => calls.push(n), events: () => '[]'
    } }
  }, { AppStorage: { setOrCreate: (k, v) => frames.set(k, v) } });
  const app = new Ability();
  const loading = app.load(stage);
  app.onForeground();
  await loading;
  assert.deepEqual(margins, [[0, 36, 0, 12]]);
  assert.deepEqual(calls, [7, '#00000000', '#00000000']);
  rotated = true;
  handlers.get('windowSizeChange')();
  assert.deepEqual(margins.at(-1), [32, 0, 0, 12]);
  app.onBackground();
  assert.equal(frames.get('igmpForeground'), false);
  const last = frames.get('igmpFrame');
  rotated = false;
  handlers.get('avoidAreaChange')();
  assert.equal(frames.get('igmpFrame'), last);
  app.onForeground();
  assert.equal(frames.get('igmpForeground'), true);
  assert.deepEqual(margins.at(-1), [0, 36, 0, 12]);
  assert.deepEqual(calls.slice(-2), [6, 7]);
  app.onWindowStageDestroy();
  assert.equal(handlers.size, 0);
  available = false;
  await app.load(stage);
  assert.deepEqual(margins.at(-1), [0, 0, 0, 0]);
}

Promise.all([media(), imports(), display()]).then(() => {
  console.log('HarmonyOS window insets, foreground, media, background tasks and imports OK');
}).catch(e => { console.error(e); process.exitCode = 1; });
