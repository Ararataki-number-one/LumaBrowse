// Instrument disposable source snapshots only. No credential or content logging.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
const revision = process.argv[2];
if (!/^[0-9a-f]{7,40}$/.test(revision)) throw Error('commit required');
const root = path.resolve('artifacts/w31', revision);
fs.mkdirSync(root, { recursive: true });
const tar = path.join(root, 'sources.tar');
execFileSync(
  'git',
  [
    'archive',
    revision,
    '--format=tar',
    '-o',
    tar,
    'src-tauri',
    'src',
    'tsconfig.json',
    'index.html',
    'package.json',
    'vite.config.ts',
  ],
  { windowsHide: true }
);
execFileSync('tar.exe', ['-xf', tar, '-C', root], { windowsHide: true });
function patch(file, edits) {
  const f = path.join(root, file);
  let s = fs.readFileSync(f, 'utf8').replaceAll('\r\n', '\n');
  for (const [a, b] of edits) {
    if (!s.includes(a)) throw Error(a);
    s = s.replace(a, b);
  }
  fs.writeFileSync(f, s);
}
patch('src-tauri/src/lib.rs', [
  [
    'pub fn try_run() -> Result<(), StartupError> {',
    'pub fn try_run() -> Result<(), StartupError> {\nlet entry=std::time::SystemTime::now();let start=std::time::Instant::now();',
  ],
  [
    'let state = initialize(data_dir, exe_dir)?;',
    'let state = initialize(data_dir, exe_dir)?;let init=start.elapsed().as_micros();',
  ],
  [
    'let win = builder.build()?;',
    'let before=start.elapsed().as_micros();let win=builder.build()?;let built=start.elapsed().as_micros();if bg{let _=std::fs::write(state_for_setup.data_dir.join("stages.json"),serde_json::json!({"entry":entry.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros(),"init":init,"before":before,"built":built}).to_string());}',
  ],
]);
patch('src/api/client.ts', [
  [
    "return tauriInvoke<BootstrapState>('get_bootstrap_state');",
    "performance.mark('boot-send');return tauriInvoke<BootstrapState>('get_bootstrap_state').then(b=>{performance.mark('boot-reply');return b});",
  ],
]);
patch('src/main.tsx', [['ReactDOM.createRoot(', "performance.mark('main');ReactDOM.createRoot("]]);
patch('src/store/useAppStore.ts', [
  ['prewarmTotpCache(data.accounts);', "performance.mark('boot-set');prewarmTotpCache(data.accounts);"],
]);
patch('index.html', [['<title>', '<script src="/timing.js"></script>\n<title>']]);
fs.mkdirSync(path.join(root, 'public'), { recursive: true });
fs.writeFileSync(
  path.join(root, 'public/timing.js'),
  "performance.mark('parser');const watch=new MutationObserver(()=>{if(document.querySelector('[data-row-profile-id]')&&document.querySelector('[data-testid=windows-search-input]')){watch.disconnect();performance.mark('table-dom');requestAnimationFrame(()=>performance.mark('table-frame'))}});watch.observe(document,{subtree:true,childList:true});"
);
