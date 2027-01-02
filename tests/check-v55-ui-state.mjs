// Run the actual TypeScript hook bodies against controllable IPC promises.
// This tests commit ordering, not WebView rendering. No native modules load.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { setImmediate as drain } from 'node:timers/promises';
import { runInNewContext } from 'node:vm';
import ts from 'typescript';
import { create } from 'zustand';
import * as lifecycle from '../src/runtime/lifecycle.ts';
import * as delayed from '../src/components/delayedPreview.ts';
import * as coordinator from '../src/store/bootstrap/coordinator.ts';
import * as revisions from '../src/store/bootstrap/revisions.ts';
import * as display from '../src/pages/ai-quota/display.ts';
import * as sessions from '../src/pages/automation-hub/sessions.ts';

function load(file, modules, globals = {}) {
  const output = ts.transpileModule(fs.readFileSync('src/' + file, 'utf8'), {
    fileName: file,
    compilerOptions: {
      module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX,
    },
  });
  const exports = {};
  runInNewContext(output.outputText, {
    exports, structuredClone, ...globals,
    require(name) {
      const key = name.replace(/^(?:\.\.?\/)+/, '');
      assert(Object.hasOwn(modules, key), 'Unexpected dependency in ' + file + ': ' + name);
      return modules[key];
    },
  }, { filename: file });
  return exports;
}

// Commit effects explicitly. The tests drive re-renders and unmounts at
// deterministic boundaries, including replies that arrive after teardown.
function model(api) {
  let next = 0;
  const slots = [];
  const effects = [];
  const messages = [];
  const toast = Object.fromEntries(['info', 'warning', 'error', 'success'].map((kind) =>
    [kind, (msg) => messages.push([kind, msg])]));
  const changed = (a, b) => !a || !b || a.length !== b.length || a.some((v, i) => !Object.is(v, b[i]));
  function useMemo(create, deps) {
    const index = next++;
    if (changed(slots[index]?.deps, deps)) slots[index] = { deps, value: create() };
    return slots[index].value;
  }
  function useEffect(create, deps) {
    const index = next++;
    if (!changed(slots[index]?.deps, deps)) return;
    effects.push(() => {
      slots[index]?.cleanup?.();
      slots[index] = { deps, cleanup: create() };
    });
  }
  const react = {
    useMemo, useEffect, useLayoutEffect: useEffect,
    useRef: (initial) => useMemo(() => ({ current: initial }), []),
    useCallback: (fn, deps) => useMemo(() => fn, deps),
    useImperativeHandle(ref, create, deps) {
      useEffect(() => {
        ref.current = create();
        return () => { ref.current = null; };
      }, deps);
    },
    useState(initial) {
      const cell = useMemo(() => ({ value: typeof initial === 'function' ? initial() : initial }), []);
      return [cell.value, (v) => { cell.value = typeof v === 'function' ? v(cell.value) : v; }];
    },
  };
  react.default = react;
  const element = (type, props) => ({ type, props });
  const modules = {
    'react/jsx-runtime': { jsx: element, jsxs: element, Fragment: 'fragment' },
    react, 'runtime/lifecycle': lifecycle, 'api/client': { api, isTauriRuntime: () => false },
    ui: { toast }, 'components/ui': { toast }, 'components/ui/toast': { toast },
  };
  modules['runtime/useRequests'] = load('runtime/useRequests.ts', { react, lifecycle });
  modules['runtime/actions'] = load('runtime/actions.ts', modules);
  function evaluate(useModel, ...args) {
    next = 0;
    const state = useModel(...args);
    for (const commit of effects.splice(0)) commit();
    return state;
  }
  return {
    messages,
    evaluate,
    hook(file, name, extra = {}, globals = {}) {
      const useModel = load(file, { ...modules, ...extra }, globals)[name];
      return (...args) => evaluate(useModel, ...args);
    },
    dispose() {
      for (const slot of slots) slot?.cleanup?.();
    },
  };
}

async function quotaOrdering() {
  const reads = [], write = Promise.withResolvers(), registration = Promise.withResolvers();
  let push, stopped = 0, timerStopped = 0;
  const test = model({
    onQuota: (event) => { push = event; return registration.promise; },
    quota({ action }) {
      if (action !== 'status') return write.promise;
      const reply = Promise.withResolvers();
      reads.push(reply);
      return reply.promise;
    },
  });
  const render = test.hook('pages/ai-quota/useRadar.ts', 'useRadar', {
    display, 'runtime/visibleInterval': { visibleInterval: () => () => timerStopped++ },
  });
  const initial = render();
  push();
  assert.equal(reads.length, 2);
  reads[1].resolve({ accounts: [], activeAccountId: 'latest' });
  await drain();
  const update = initial.run('set_strategy');
  push();
  push();
  assert.equal(reads.length, 2, 'A pending write must not race a status poll');
  write.resolve({ accounts: [], activeAccountId: 'edited' });
  assert(await update);
  assert.equal(reads.length, 3, 'Several pushes need only one trailing read');
  reads[0].resolve({ accounts: [], activeAccountId: 'obsolete' });
  await drain();
  assert.equal(render().v.activeAccountId, 'edited');
  const expired = { accounts: [{ id: 'a', status: 'cooldown', cooldownUntilMs: 1 }] };
  reads[2].resolve(expired);
  await drain();
  render();
  assert.equal(reads.length, 4);
  reads[3].resolve(structuredClone(expired));
  await drain();
  render();
  assert.equal(reads.length, 4, 'Identical expired data must not create a status feedback loop');
  test.dispose();
  push();
  registration.resolve(() => stopped++);
  await drain();
  assert.deepEqual([reads.length, stopped, timerStopped], [4, 1, 1]);
}

async function kernelPushWins() {
  const slow = Promise.withResolvers(), initial = Promise.withResolvers();
  let notify;
  const test = model({
    fetchKernelCatalog: (force) => force ? Promise.resolve(['fresh']) : initial.promise,
    inspectKernelsHealth: () => slow.promise,
    onKernelMaintenanceUpdated: async (fn) => { notify = fn; return () => {}; },
  });
  const render = test.hook('pages/kernels/useKernelInventory.ts', 'useKernelInventory');
  const inventory = render();
  notify({ brokenCount: 0 });
  await inventory.loadCatalog(true);
  slow.resolve({ brokenCount: 2 });
  initial.resolve(['stale']);
  await drain();
  assert.equal(render().healthReport.brokenCount, 0);
  assert.equal(render().catalog[0], 'fresh');
  test.dispose();
}

async function quotaInitialFailure() {
  let calls = 0;
  const test = model({
    onQuota: async () => () => {},
    quota: async () => {
      if (!calls++) throw Error('offline');
      return { accounts: [] };
    },
  });
  const render = test.hook('pages/ai-quota/useRadar.ts', 'useRadar', {
    display, 'runtime/visibleInterval': { visibleInterval: () => () => {} },
  });
  render();
  await drain();
  assert.equal(typeof render().retry, 'function');
  await render().retry();
  assert.equal(render().retry, undefined);
  assert.equal(render().v.accounts.length, 0);
  test.dispose();
}

async function mediaIdentity() {
  for (const widget of [false, true]) {
    const first = Promise.withResolvers();
    const test = model({
      parseMediaUrl: (url) => url === 'old' ? first.promise :
        Promise.resolve({ url, formatOptions: [{ id: 'format' }] }),
    });
    const render = test.hook('components/usePreview.ts', 'useMediaPreview', { delayedPreview: delayed });
    render(widget).setUrl('old');
    const pending = render(widget).handleParse();
    render(widget).setUrl('new');
    await render(widget).handleParse();
    first.resolve({ url: 'old', formatOptions: [] });
    await pending;
    assert.equal(render(widget).parsed.url, 'new');
    render(widget).setProfileId('12');
    assert.equal(render(widget).parsed, null);
    assert.equal(render(widget).selectedFormat, 'best');
    test.dispose();
  }
}

async function previewBeforeCommit() {
  const slow = Promise.withResolvers(), bundle = Promise.withResolvers(), restore = Promise.withResolvers();
  const boot = { profiles: [{ id: 1 }, { id: 2 }] };
  let imports = 0, settings = 0, restores = 0;
  const test = model({
    analyzeStorageUsage: async () => ({}), runIntegrityHealthCheck: async () => ({}),
    importSettingsPreview: (text) => text === 'old' ? slow.promise : Promise.resolve([{ name: text }]),
    importSettingsCommit: async () => { settings++; return [1]; },
    syncPreviewLpenv: (path) => path === 'first' ? bundle.promise :
      Promise.resolve({ environments: [{ syncUuid: 'next' }] }),
    syncImportLpenv: async () => { imports++; throw Error('expired'); },
    previewProfileBackup: () => { restores++; return restore.promise; },
  });
  const render = test.hook('pages/data/useDataPageModel.tsx', 'useDataPageModel', {
    'store/bootstrap/coordinator': coordinator,
    'store/bootstrap/selectors': { useFields: () => boot },
    'store/useAppStore': { useAppStore: () => async () => {} },
    'theme/tokens': {},
  });
  render().setImportModalOpen(true);
  render().setImportText('old');
  const pending = render().handlePreviewSettingsImport();
  render().setImportText('new');
  slow.resolve([{ name: 'old' }]);
  await pending;
  assert.equal(render().importPreview.length, 0);
  await render().handleCommitSettingsImport();
  assert.equal(settings, 0);
  await render().handlePreviewSettingsImport();
  assert.equal(render().importPreview[0].name, 'new');
  const confirm = render().handleCommitSettingsImport;
  await Promise.all([confirm(), confirm()]);
  assert.equal(settings, 1);
  render().setLpenvImportPath('first');
  render().setLpenvImportPass('sample');
  const preview = render().handlePreviewLpenv();
  render().setLpenvImportPath('second');
  bundle.resolve({ environments: [{ syncUuid: 'previous' }] });
  await preview;
  assert.equal(render().lpenvPreview, null);
  assert.equal(render().lpenvPreviewBusy, false);
  await render().handlePreviewLpenv();
  render().setLpenvImportIdentity('updated');
  await render().handleCommitLpenvImport();
  assert.equal(imports, 0);
  await render().handlePreviewLpenv();
  const apply = render().handleCommitLpenvImport;
  await Promise.all([apply(), apply()]);
  assert.equal(imports, 1);
  assert.equal(render().lpenvPreview, null);
  assert.equal(render().lpenvSelectedUuids.length, 0);
  const oldTarget = render().handlePreviewProfileRestore('fixture');
  render().setBackupProfileId(2);
  render();
  restore.resolve({ profileName: 'previous' });
  await oldTarget;
  assert.equal(restores, 1);
  assert.equal(render().restorePreview, null);
  test.dispose();
}

async function proxyProbeConsent() {
  for (const [restricted, geolocationMode, latitude, expected] of [
    [false, 'block', 35, 'block'],
    [true, 'prompt', 35, 'prompt'],
    [false, 'prompt', 91, 'prompt'],
    [false, 'prompt', 35, 'custom'],
  ]) {
    const boot = {
      profiles: [{ id: 1, config: {
        restricted, proxy: 'http://127.0.0.1:1',
        fingerprint: { geolocationMode, geoLatitude: 1, geoLongitude: 2 },
      } }],
      routes: [], detectedEngines: [], prefs: {},
    };
    const late = Promise.withResolvers();
    let probes = 0;
    const test = model({
      probeProxyAddress: () => probes++ ? late.promise : Promise.resolve({
        ok: true, latitude, longitude: 135, timezone: 'Asia/Tokyo',
      }),
    });
    const render = test.hook('pages/profile-editor/useProfileEditorPageModel.tsx', 'useProfileEditorPageModel', {
      'store/bootstrap/selectors': { useFields: () => boot, routeIndex: () => ({ byId: new Map() }) },
      'store/useAppStore': { useAppStore: (select) => select({ editingProfileId: 1 }) },
      'theme/tokens': { KEEP_PROXY_SENTINEL: 'keep', resolveActualKernelMeta: () => ({}) },
      'utils/fingerprintAudit': { useFingerprintPreview: () => undefined, auditFingerprintConsistency: () => [] },
      defaults: { maskProxyForSummary: () => 'proxy' },
    });
    await render().handleProbeCustomProxy();
    const fp = render().config.fingerprint;
    assert.equal(fp.geolocationMode, expected);
    assert.equal(fp.geoLatitude, expected === 'custom' ? latitude : 1);
    assert.equal(fp.geoLongitude, expected === 'custom' ? 135 : 2);
    assert.equal(fp.timezone, 'Asia/Tokyo');
    const stale = render().handleProbeCustomProxy();
    render().setCustomProxyInput('http://127.0.0.1:2');
    render();
    late.resolve({ ok: true, timezone: 'Europe/Berlin', latitude: 52, longitude: 13 });
    await stale;
    assert.equal(render().config.fingerprint, fp, 'Discard a response for a replaced route');
    assert.equal(probes, 2);
    test.dispose();
  }
}

async function profileEvents() {
  const listeners = new Map(), registered = Promise.withResolvers(), size = Promise.withResolvers();
  let stops = 0, tabUpdates = 0;
  const api = new Proxy({ windowIsMaximized: () => size.promise }, {
    get(target, method) {
      if (method in target) return target[method];
      assert.match(method, /^on[A-Z]/);
      return (receive) => { listeners.set(method, receive); return registered.promise; };
    },
  });
  const { subscribe } = load('store/app/subscriptions.ts', {
    'runtime/lifecycle': lifecycle, 'api/client': { api }, 'theme/tokens': {},
    useBatchTaskStore: {}, mutations: {}, appearance: {},
    useTelemetryStore: { useTelemetryStore: { getState: () => ({
      setTabs: () => tabUpdates++, clearProfile: () => {}, setTabsCount: () => {},
    }) } },
  }, { window: new EventTarget() });
  const store = create(() => ({
    bootstrap: { profiles: [{ id: 1 }], projects: [], running: [{ profileId: 1, pid: 10, cdpPort: 3001 }] },
  }));
  const dispose = await subscribe(store.setState, store.getState);
  listeners.get('onWindowMaximizedChanged')({ maximized: true });
  size.resolve(false);
  listeners.get('onProfileStatusChanged')({ profileId: 1, running: true, pid: 11, cdpPort: 3002 });
  listeners.get('onProfileStatusChanged')({ profileId: 1, running: true, pid: 10, launchMs: 17 });
  assert.equal(store.getState().bootstrap.running[0].pid, 11);
  for (const port of [3001, 3002]) listeners.get('onProfileTabsUpdated')({
    profileId: 1, tabs: [{ wsUrl: 'ws://127.0.0.1:' + port + '/devtools/page/a' }],
  });
  listeners.get('onProfileStatusChanged')({ profileId: 1, running: false });
  listeners.get('onProfileTabsUpdated')({ profileId: 1, tabs: [] });
  assert.equal(tabUpdates, 1);
  dispose();
  dispose();
  registered.resolve(() => stops++);
  await drain();
  assert.equal(stops, listeners.size);
  assert.equal(store.getState().windowMaximized, true);
  listeners.get('onWindowMaximizedChanged')({ maximized: false });
  assert.equal(store.getState().windowMaximized, true);
}

async function writeOrdering() {
  const save = coordinator.serialWrites(), slow = Promise.withResolvers(), events = [];
  const first = save(() => { events.push('first'); return slow.promise; });
  const following = save(() => { events.push('next'); return Promise.resolve(7); });
  await drain();
  assert.deepEqual(events, ['first']);
  slow.reject(Error('not saved'));
  await assert.rejects(first, /not saved/);
  assert.equal(await following, 7);
  assert.deepEqual(events, ['first', 'next']);
}

async function rollbackIsolation() {
  const waiting = Promise.withResolvers();
  let refreshes = 0;
  const { optimisticActions } = load('store/app/optimistic.ts', {
    'api/client': { api: { deleteProfiles: () => waiting.promise, deleteAccount: async () => { throw Error('reject'); } } },
    'bootstrap/revisions': revisions,
    mutations: { bumpRollbackCounter: () => {}, markSelfMutation: () => {} },
  });
  const initial = [{ id: 'a' }];
  const store = create((set, get) => ({
    selectedProfileIds: [1],
    bootstrap: { profiles: [{ id: 1 }, { id: 2 }], accounts: initial },
    refreshState: async () => { refreshes++; },
    ...optimisticActions(set, get),
  }));
  const operation = store.getState().optimisticTrashProfiles([1]);
  const newer = [{ id: 1 }, { id: 2, favorite: true }];
  store.setState({ bootstrap: { ...store.getState().bootstrap, profiles: newer }, selectedProfileIds: [2] });
  waiting.reject(Error('reject'));
  await assert.rejects(operation, /reject/);
  assert.equal(store.getState().bootstrap.profiles, newer);
  assert.deepEqual(store.getState().selectedProfileIds, [2]);
  assert.equal(refreshes, 1);
  await assert.rejects(store.getState().optimisticDeleteAccount('a'), /reject/);
  assert.equal(store.getState().bootstrap.accounts, initial);
}

async function canvasOrdering() {
  const first = Promise.withResolvers();
  const writes = [];
  const pending = new Map();
  let serial = 0;
  const window = {
    setTimeout(run) { pending.set(++serial, run); return serial; },
    clearTimeout(key) { pending.delete(key); },
  };
  const tick = () => {
    const callbacks = [...pending.values()];
    pending.clear();
    for (const fn of callbacks) fn();
  };
  const layout = (name) => ({ boards: [{ id: 'a', name, widgets: [] }], activeBoardId: 'a' });
  const { useWorkbenchCanvasStore: canvas } = load('store/useWorkbenchCanvasStore.ts', {
    'bootstrap/coordinator': coordinator, zustand: { create },
    'api/client': { api: { saveWorkbenchCanvasLayout: async (state) => {
      writes.push(state.boards[0].name);
      if (writes.length === 1) await first.promise;
    } } },
    'types/workbenchCanvas': { createDefaultCanvasLayout: () => layout('before'), parseCanvasLayout: (raw) => raw },
  }, { window, localStorage: { getItem() {}, setItem() {} } });
  const actions = canvas.getState();
  actions.renameBoard('a', 'first');
  actions.hydrateFromBackend(layout('stale'), true);
  assert.equal(canvas.getState().layout.boards[0].name, 'first');
  tick();
  await drain();
  for (const name of ['second', 'third']) { actions.renameBoard('a', name); tick(); }
  actions.hydrateFromBackend(layout('stale'), true);
  assert.deepEqual(writes, ['first']);
  first.resolve();
  await drain();
  assert.deepEqual(writes, ['first', 'third']);
  assert.equal(canvas.getState().layout.boards[0].name, 'third');
  actions.hydrateFromBackend(layout('latest'), true);
  assert.equal(canvas.getState().layout.boards[0].name, 'latest');
}

async function inboxAndUpdateEvents() {
  const wipe = Promise.withResolvers(), check = Promise.withResolvers(), status = Promise.withResolvers();
  const inbox = [{ id: 'replacement' }];
  const update = { currentVersion: 'sample', downloadState: 'ready' };
  const { useSyncUpdaterStore: store } = load('store/useSyncUpdaterStore.ts', {
    'bootstrap/coordinator': coordinator, 'runtime/lifecycle': lifecycle, zustand: { create },
    'api/client': { api: {
      syncDismissInboxItem: () => wipe.promise, syncListInbox: async () => inbox,
      updaterCheckNow: () => check.promise, updaterGetStatus: async () => update,
      syncGetStatus: () => status.promise,
    } },
    'components/ui': {}, useWorkbenchStore: {},
  });
  const actions = store.getState();
  const deletion = actions.dismissInboxItem('*');
  store.setState({ inboxItems: inbox });
  wipe.resolve(true);
  await deletion;
  assert.equal(store.getState().inboxItems, inbox);
  const querying = actions.checkForUpdates(true);
  store.setState({ updateStatus: update });
  check.resolve({ downloadState: 'idle' });
  await querying;
  assert.equal(store.getState().updateStatus, update);
  assert.equal(store.getState().updateChecking, false);
  const connecting = actions.refreshSyncStatus();
  await drain();
  const pending = { requestId: 'current' };
  actions.setActivePairRequest(pending);
  status.resolve({ pendingPairRequests: [] });
  await connecting;
  assert.equal(store.getState().activePairRequest, pending);
}

async function gridReplacement() {
  const test = model({});
  const pending = [];
  const a = { profileId: 9, pid: 104, cdpPort: 5200 };
  const b = { profileId: 10, pid: 105, cdpPort: 5201 };
  const boot = { bootstrap: { running: [a], profiles: [] } };
  const window = new EventTarget();
  const render = test.hook('pages/AutomationHubPage.tsx', 'AutomationHubPage', {
    'lucide-react': {}, 'runtime/visibleInterval': {},
    'store/useAppStore': { useAppStore: Object.assign((select) => select(boot), { getState: () => boot }) },
    'api/flagshipClient': { flagshipApi: {
      listMacros: async () => [], auditFleet: async () => null,
      captureGridWall: () => {
        const reply = Promise.withResolvers();
        pending.push(reply);
        return reply.promise;
      },
    } },
    'automation-hub/sessions': sessions,
    'automation-hub/GridWallTab': { GridWallTab: 'grid' },
    'automation-hub/RpaMacrosTab': { RpaMacrosTab: 'macros' },
    'automation-hub/SynchronizerTab': { SynchronizerTab: 'sync' },
    'automation-hub/TargetSelector': { TargetSelector: 'targets' },
  }, { window, document: { hidden: false, hasFocus: () => true } });
  const read = (type) => render().props.children.props.children.find((node) => node?.type === type).props;
  assert.equal(read('sync').selectedIds[0], a.profileId);
  boot.bootstrap.running = [b];
  assert.equal(read('sync').selectedIds.length, 0, 'Replacement must not inherit a target');
  assert.equal(pending.length, 2);
  pending[1].resolve([a, b]);
  await drain();
  pending[0].resolve([a]);
  await drain();
  assert.equal(read('grid').tiles.length, 1);
  assert.equal(read('grid').tiles[0].pid, b.pid);
  test.dispose();
  window.dispatchEvent(new Event('focus'));
  assert.equal(pending.length, 2);
}

async function paletteReplacement() {
  const local = [], remote = [], closing = Promise.withResolvers();
  const queue = (items) => {
    const result = Promise.withResolvers();
    items.push(result);
    return result.promise;
  };
  const state = { bootstrap: { running: [{ profileId: 1, pid: 10, cdpPort: 5211 }] } };
  const sync = {
    syncStatus: { trustedPeers: [{ nodeId: 'A', pairedAtMs: 1 }] },
    fetchRemoteTabs: () => queue(remote),
  };
  const test = model({ listAllRunningTabs: () => queue(local), closeProfileTab: () => closing.promise });
  let focusTimers = 0, cleared = 0;
  const hook = test.hook('components/command-palette/tabs.tsx', 'usePaletteTabs', {
    'lucide-react': {},
    'store/useAppStore': { useAppStore: { getState: () => state } },
    'store/useSyncUpdaterStore': { useSyncUpdaterStore: Object.assign((select) => select(sync), { getState: () => sync }) },
  }, { window: { setTimeout: () => ++focusTimers, clearTimeout: () => cleared++ } });
  const render = () => hook(true, state.bootstrap.running);
  render();
  local[0].resolve([{ profileId: 1, targetId: 'A' }]);
  remote[0].resolve([{ peerNodeId: 'A' }]);
  await drain();
  const first = render();
  assert.equal(first.liveTabs[0].targetId, 'A');
  assert.equal(first.remoteTabs[0].peerNodeId, 'A');
  const pendingClose = first.handleCloseLiveTab(first.liveTabs[0], { stopPropagation() {} });
  state.bootstrap.running = [{ profileId: 1, pid: 11, cdpPort: 5212 }];
  assert.equal(render().liveTabs.length, 0);
  assert.equal(remote.length, 1);
  sync.syncStatus.trustedPeers = [{ nodeId: 'B', pairedAtMs: 2 }];
  assert.equal(render().remoteTabs.length, 0);
  assert.equal(local.length, 2);
  state.bootstrap.running = [{ profileId: 2, pid: 12, cdpPort: 5213 }];
  sync.syncStatus.trustedPeers = [{ nodeId: 'C', pairedAtMs: 3 }];
  render();
  local[2].resolve([{ profileId: 2, targetId: 'current' }, { profileId: 1, targetId: 'removed' }]);
  remote[2].resolve([{ peerNodeId: 'C' }, { peerNodeId: 'B' }]);
  await drain();
  local[1].resolve([{ profileId: 1, targetId: 'old' }]);
  remote[1].resolve([{ peerNodeId: 'B' }]);
  closing.resolve();
  await pendingClose;
  await drain();
  assert.equal(local.length, 3);
  assert.equal(render().liveTabs.length, 1);
  assert.equal(render().liveTabs[0].targetId, 'current');
  assert.equal(render().remoteTabs.length, 1);
  assert.equal(render().remoteTabs[0].peerNodeId, 'C');
  assert.equal(focusTimers, 1);
  test.dispose();
  assert.equal(cleared, 1);
}

function tableDragDisposal() {
  const test = model({});
  const window = new EventTarget();
  const document = { body: { style: { cursor: 'auto' } } };
  const events = [];
  const header = test.hook('pages/windows/paged/TableHeader.tsx', 'TableHeader', {
    'lib/cn': { cn: () => '' },
  }, { window, document });
  const table = header({ model: {
    colWidths: { code: 128 },
    renderSortTitle: () => '',
    handleGuideChange: () => {},
    handleColResize: (_key, _value, confirm) => events.push(confirm),
  } });
  const cell = table.props.children.props.children.find((child) => child?.props?.colKey === 'code');
  const column = test.evaluate(cell.type, cell.props);
  const handle = column.props.children.find((child) => child?.props?.role === 'separator');
  const press = () => handle.props.onMouseDown({ clientX: 25, preventDefault() {}, stopPropagation() {} });
  const move = () => window.dispatchEvent(Object.assign(new Event('mousemove'), { clientX: 50 }));
  press();
  move();
  window.dispatchEvent(new Event('blur'));
  assert.equal(document.body.style.cursor, 'auto');
  assert.deepEqual(events, [false, true]);
  press();
  assert.equal(document.body.style.cursor, 'col-resize');
  test.dispose();
  move();
  window.dispatchEvent(new Event('mouseup'));
  assert.equal(document.body.style.cursor, 'auto');
  assert.deepEqual(events, [false, true]);
}

async function accountDraftLifetime() {
  const test = model({});
  const saved = Promise.withResolvers(), ref = { current: null }, profiles = [];
  const render = test.hook('pages/accounts/AccountEditorModal.tsx', 'AccountEditorModal', {
    'lucide-react': {}, 'theme/tokens': {}, 'runtime/totp': { prewarmTotpCache() {} },
    'store/useAppStore': { useAppStore: Object.assign(() => () => saved.promise, { getState: () => ({}) }) },
  });
  const dialog = () => render({ ref, profiles }).props;
  const findTestId = (node, id) => {
    if (!node || typeof node !== 'object') return null;
    if (Array.isArray(node)) {
      for (const item of node) {
        const hit = findTestId(item, id);
        if (hit) return hit;
      }
      return null;
    }
    if (node.props?.['data-testid'] === id) return node;
    return findTestId(node.props?.children, id);
  };
  const input = (field) => findTestId(dialog().children, 'account-' + field + '-input').props;
  dialog();
  ref.current.open({ id: 'A', platform: 'demo', username: 'A' });
  for (const field of ['password', 'totp']) input(field).onChange({ target: { value: 'sample' } });
  dialog().footer.props.children[1].props.onClick();
  dialog().onOpenChange(false);
  for (const field of ['password', 'totp']) assert.equal(input(field).value, '');
  ref.current.open({ id: 'B', platform: 'demo', username: 'B' });
  saved.resolve();
  await drain();
  assert.equal(dialog().open, true);
  assert.equal(input('username').value, 'B');
  assert.equal(test.messages.filter(([tone]) => tone === 'success').length, 1);
  test.dispose();
}

for (const run of [
  quotaOrdering, quotaInitialFailure, kernelPushWins, mediaIdentity, previewBeforeCommit, proxyProbeConsent,
  profileEvents, writeOrdering, rollbackIsolation, canvasOrdering, inboxAndUpdateEvents,
  gridReplacement, paletteReplacement, tableDragDisposal, accountDraftLifetime,
]) {
  await run();
  console.log('PASS', run.name);
}
