import React from 'react';
import ReactDOM from 'react-dom/client';
import { flushSync } from 'react-dom';
import './theme/global.css';
import './theme/tokens-v3.css';
import { App } from './App';
import { prepareInitialState } from './store/useAppStore';
import { loadInitialTable } from './runtime/tableViews';

performance.mark('main');
// Rendering the loading shell while WebView2 is still evaluating the table
// can delay that module by a whole compositor frame. Mount populated state
// directly when ready, with the existing loading/error UI for slower stores.
const root = ReactDOM.createRoot(document.getElementById('root')!);
let mounted = false;
function mount() {
  mounted = true;
  root.render(
    <React.StrictMode>
      <App />
    </React.StrictMode>
  );
}
const loadingTimer = window.setTimeout(mount, 120);
void prepareInitialState(loadInitialTable).then(() => {
  window.clearTimeout(loadingTimer);
  // Commit the populated first view in the bootstrap task. Subsequent
  // updates and the slow-store fallback retain React's normal scheduling.
  if (!mounted) flushSync(mount);
});
