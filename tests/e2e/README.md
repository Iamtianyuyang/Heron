# End-to-end checks

Frontend UI changes are verified in the real Tauri window with Playwright. Playwright does not launch Heron: start the desktop app with WebView2 remote debugging, then attach the runner over CDP.

1. Start an isolated desktop instance. Use a separate identifier, a non-default Vite port, an isolated `HERON_DATA_DIR`, and the WebView2 debugging argument. The test data root must contain a real recent project.

   ```bash
   HERON_DATA_DIR=<isolated-data> HERON_PLUGINS_DIR=<plugins> \
   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9224 \
   npm run tauri dev -- --config <isolated-tauri-config>
   ```

2. Run the smoke check:

   ```bash
   CDP_URL=http://127.0.0.1:9224 npm run test:e2e
   ```

The smoke opens the recent project, checks that the runtime selector does not offer the generic `acp` entry, configures OpenCode ACP with a detected OpenCode path, reads its real model list, selects `opencode/deepseek-v4.1-flash`, saves, sends a real message, and requires the reply marker. Set `HERON_E2E_OPENCODE` when detection is unavailable, `HERON_E2E_MODEL` to use a different model, and `HERON_E2E_SHOTS` to a directory to keep a screenshot. The tests must never modify the user's live configuration or project.

To verify Pi file changes, configure a working Pi CLI in the isolated desktop app. Open a disposable project with a `code/` directory. The check creates and edits a test file and verifies the read-only Monaco diff and the applied status.

```bash
HERON_E2E_ISOLATED=1 CDP_URL=http://127.0.0.1:9224 node tests/e2e/run.mjs tests/e2e/pi-diff.mjs
```

A plain browser page without Tauri IPC is not valid evidence. Unit, SSR, and jsdom tests supplement this check; they do not replace it.
