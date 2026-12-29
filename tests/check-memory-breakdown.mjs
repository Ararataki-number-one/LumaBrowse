// Same-snapshot reconciliation: two successive OS samples need not be identical.
import assert from 'node:assert/strict';

const expectedKeys = ['pid', 'rootPid', 'profileId', 'image', 'role',
  'privateBytes', 'workingSetBytes', 'privateWorkingSetBytes'].sort();
const names = new Set(['LumaBrowse.exe', 'msedgewebview2.exe', 'chrome.exe', 'msedge.exe',
  'chromium.exe', 'brave.exe', 'servoshell.exe', 'servo.exe', 'camoucat.exe', 'camoufox.exe',
  'firefox.exe', 'other']);
const roles = new Set(['gpu', 'main', 'utility', 'network', 'renderer', 'other']);
const measures = ['privateBytes', 'workingSetBytes', 'privateWorkingSetBytes'];
const sum = (rows, key) => rows.reduce((total, row) => total + row[key], 0);
const capitalize = key => key[0].toUpperCase() + key.slice(1);

export function verifyBreakdown({ source, snapshot, processes }, managerPid, profiles, tracked) {
  assert(['basic', 'toolhelp'].includes(source));
  assert.equal(snapshot.profiles.length, profiles.size);
  assert.deepEqual(new Set(snapshot.profiles.map(p => p.profileId)), profiles);
  const ids = new Set();
  for (const proc of processes) {
    assert.deepEqual(Object.keys(proc).sort(), expectedKeys);
    assert(names.has(proc.image) && roles.has(proc.role));
    assert(Number.isSafeInteger(proc.pid) && proc.pid > 0 && !ids.has(proc.pid));
    ids.add(proc.pid);
    tracked.add(proc.pid);
    for (const field of measures) assert(Number.isSafeInteger(proc[field]) && proc[field] >= 0);
    assert(proc.privateWorkingSetBytes <= proc.workingSetBytes);
    assert(proc.profileId === null || profiles.has(proc.profileId));
  }
  const manager = processes.filter(p => p.profileId === null);
  assert(manager.some(p => p.pid === managerPid && p.image === 'LumaBrowse.exe' && p.role === 'main'));
  assert(manager.every(p => p.rootPid === managerPid));
  for (const role of ['gpu', 'renderer', 'network']) {
    assert(manager.some(p => p.image === 'msedgewebview2.exe' && p.role === role), 'Manager missing ' + role);
  }
  assert.equal(manager.length, snapshot.managerProcessCount);
  for (const profile of snapshot.profiles) {
    const members = processes.filter(p => p.profileId === profile.profileId);
    assert(members.some(p => p.pid === profile.rootPid && p.role === 'main'));
    assert(members.some(p => p.role === 'renderer'), 'Missing profile renderer');
    assert(members.every(p => p.rootPid === profile.rootPid));
    assert.equal(members.length, profile.processCount);
    for (const field of measures) assert.equal(sum(members, field), profile[field]);
  }
  assert.equal(snapshot.totalBrowserProcesses, processes.length - manager.length);
  for (const field of measures) {
    assert.equal(sum(manager, field), snapshot['manager' + capitalize(field)]);
    assert.equal(sum(snapshot.profiles, field), snapshot['totalBrowsers' + capitalize(field)]);
  }
}
