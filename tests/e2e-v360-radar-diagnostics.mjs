// Reuse the real WebView2 harness and extend it with Phase 5 assertions.
process.env.LUMA_QA_PHASE5 = '1';
await import('./e2e-v350-radar.mjs');
