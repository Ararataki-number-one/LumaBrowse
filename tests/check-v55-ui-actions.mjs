// Static checks complement the lifecycle tests for branches requiring a native app.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import ts from 'typescript';

const errors = [];
let modules = 0, effects = 0, listeners = 0, guarded = 0;
for (const relative of fs.readdirSync('src', { recursive: true })) {
  if (!/\.tsx?$/.test(relative)) continue;
  const name = relative.replaceAll('\\', '/');
  const source = fs.readFileSync(path.join('src', relative), 'utf8');
  const file = ts.createSourceFile(name, source, ts.ScriptTarget.Latest, true);
  const locations = new Map();
  modules++;
  function fail(node, reason) {
    errors.push(name + ':' + (file.getLineAndCharacterOfPosition(node.getStart(file)).line + 1) + ' ' + reason);
  }
  const read = (node) => node.getText(file).replace(/\s+/g, '');
  function directHandler(node) {
    const owner = ts.isJsxExpression(node.parent) ? node.parent.parent : node.parent;
    return (ts.isJsxAttribute(owner) || ts.isPropertyAssignment(owner))
      && /^(?:on[A-Z]|run$)/.test(read(owner.name));
  }
  function visit(node) {
    if (ts.isCallExpression(node)) {
      const ref = read(node.expression);
      if (/^(?:React\.)?use(?:Layout)?Effect$/.test(ref)) effects++;
      if (ref === 'guardAction') guarded++;
      if (ref === 'observe' || /^(api|flagshipApi)\.on[A-Z]/.test(ref)) listeners++;
      if (/^(api|flagshipApi)\.on[A-Z]/.test(ref)) {
        // These two owners must wait for both subscriptions before their first read.
        const joined = name === 'components/useAiActivity.ts' || name === 'components/useViewerStream.ts';
        if (!joined || !/Promise\.all(?:Settled)?\(listeners\)/.test(source) ||
            !/listener\.then\(\(off\) => off\(\)\)\.catch/.test(source))
          fail(node, 'Unowned asynchronous event registration');
      }
      if (/^(window|document|mediaQuery)\??\.(add|remove)EventListener$/.test(ref)) {
        const op = ref.includes('addEventListener') ? 1 : -1;
        const options = node.arguments[2] && read(node.arguments[2]);
        const capture = options === 'true' || options?.includes('capture:true');
        const key = [ref.split('.')[0], read(node.arguments[0]), read(node.arguments[1]), !!capture].join(' ');
        locations.set(key, (locations.get(key) ?? 0) + op);
      }
    }
    if (ts.isAwaitExpression(node)) {
      for (let p = node.parent; p; p = p.parent) {
        if (ts.isTryStatement(p) && p.catchClause && node.end <= p.tryBlock.end) break;
        if (ts.isFunctionLike(p)) {
          if (directHandler(p)) fail(node, 'Uncaught await in a UI handler');
          break;
        }
      }
    }
    if (ts.isVoidExpression(node)) {
      const call = read(node.expression);
      if (/^(api|flagshipApi)\./.test(call) && !call.includes('.catch('))
        fail(node, 'Detached IPC call without a rejection handler');
    }
    ts.forEachChild(node, visit);
  }
  visit(file);
  for (const [key, balance] of locations) if (balance !== 0) errors.push(name + ' unpaired ' + key);
}
assert.deepEqual(errors, []);
assert(modules && effects && listeners && guarded, 'Empty lifecycle scan');
console.log('PASS uiActionOwnership', { modules, effects, listeners, guarded });
