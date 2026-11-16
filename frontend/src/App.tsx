import { useCallback, useEffect, useRef, useState } from "react";
import logo from "../../assets/brand/icons/logo-128.png";
import { ActivityRail } from "./components/ActivityRail";
import { AgentPanel } from "./components/AgentPanel";
import { AppBar } from "./components/AppBar";
import { EditorArea } from "./components/EditorArea";
import { Explorer } from "./components/Explorer";
import { CloseIcon } from "./components/Icons";
import { SettingsDialog } from "./components/SettingsDialog";
import { StartScreen } from "./components/StartScreen";
import { StatusBar } from "./components/StatusBar";
import { TheoryPanel } from "./components/TheoryPanel";
import { useWorkspace } from "./hooks/useWorkspace";
import { createBridge } from "./lib/bridge";
import { errorMessage } from "./lib/errors";
import type { Bridge, Settings } from "./lib/types";

function useViewportWidth(): number {
  const [width, setWidth] = useState(() => window.innerWidth);
  useEffect(() => {
    const onResize = () => setWidth(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  return width;
}

export default function App() {
  const [bridge, setBridge] = useState<Bridge | null>(null);
  const [bridgeError, setBridgeError] = useState<string | null>(null);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [panels, setPanels] = useState({
    explorer: true,
    theory: true,
    agent: true,
  });
  const [activeLine, setActiveLine] = useState(1);
  const autoClosed = useRef({ theory: false, explorer: false });
  const width = useViewportWidth();
  const workspace = useWorkspace(bridge);

  useEffect(() => {
    let cancelled = false;
    void createBridge()
      .then((created) => {
        if (!cancelled) {
          setBridge(created);
        }
      })
      .catch((cause) => {
        if (!cancelled) {
          setBridgeError(errorMessage(cause));
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const loadSettings = useCallback(async () => {
    if (!bridge) {
      return;
    }
    try {
      setSettings(await bridge.getSettings());
      setSettingsError(null);
    } catch (cause) {
      setSettingsError(errorMessage(cause));
    }
  }, [bridge]);

  const closeSettings = useCallback(() => setSettingsOpen(false), []);

  useEffect(() => {
    void loadSettings();
  }, [loadSettings]);

  useEffect(() => {
    if (width < 1180) {
      autoClosed.current.theory = true;
      setPanels((current) =>
        current.theory ? { ...current, theory: false } : current,
      );
    } else if (autoClosed.current.theory) {
      autoClosed.current.theory = false;
      setPanels((current) =>
        current.theory ? current : { ...current, theory: true },
      );
    }
    if (width < 1000) {
      autoClosed.current.explorer = true;
      setPanels((current) =>
        current.explorer ? { ...current, explorer: false } : current,
      );
    } else if (autoClosed.current.explorer) {
      autoClosed.current.explorer = false;
      setPanels((current) =>
        current.explorer ? current : { ...current, explorer: true },
      );
    }
  }, [width]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.key === ",") {
        event.preventDefault();
        setSettingsOpen((open) => !open);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const columns = [
    "46px",
    panels.agent ? "280px" : null,
    panels.explorer ? "196px" : null,
    "minmax(0, 1fr)",
    panels.theory ? "300px" : null,
  ]
    .filter((value): value is string => Boolean(value))
    .join(" ");

  const loading = (!bridge && !bridgeError) || (bridge && workspace.booting);

  return (
    <div className="app">
      <AppBar
        project={workspace.project}
        mode={bridge?.mode ?? "unavailable"}
        busy={workspace.busy}
        onOpenProject={() => void workspace.openDialog()}
        onCloseProject={() => void workspace.closeProject()}
        onOpenSettings={() => setSettingsOpen(true)}
      />
      {workspace.error ? (
        <div className="app-banner" role="alert">
          <span>{workspace.error}</span>
          <button
            className="icon-button is-small"
            type="button"
            onClick={workspace.clearError}
            aria-label="关闭提示"
            title="关闭提示"
          >
            <CloseIcon size={14} />
          </button>
        </div>
      ) : null}
      {loading ? (
        <main className="splash">
          <img src={logo} alt="" className="splash-logo" />
          <span className="splash-name">Heron</span>
          <p>正在读取项目…</p>
        </main>
      ) : bridgeError ? (
        <StartScreen
          busy={false}
          error={bridgeError}
          canOpenExample={false}
          onOpenProject={() => undefined}
          onOpenExample={() => undefined}
        />
      ) : !bridge ? null : !workspace.project ? (
        <StartScreen
          busy={workspace.busy}
          error={null}
          canOpenExample={bridge.canOpenExample}
          onOpenProject={() => void workspace.openDialog()}
          onOpenExample={() => void workspace.openExample()}
        />
      ) : (
        <>
          <main className="workspace" style={{ gridTemplateColumns: columns }}>
            <ActivityRail
              explorerOpen={panels.explorer}
              theoryOpen={panels.theory}
              agentOpen={panels.agent}
              onToggleExplorer={() =>
                setPanels((current) => ({
                  ...current,
                  explorer: !current.explorer,
                }))
              }
              onToggleTheory={() =>
                setPanels((current) => ({
                  ...current,
                  theory: !current.theory,
                }))
              }
              onToggleAgent={() =>
                setPanels((current) => ({
                  ...current,
                  agent: !current.agent,
                }))
              }
              onOpenSettings={() => setSettingsOpen(true)}
            />
            {panels.agent ? (
              <AgentPanel
                bridge={bridge}
                settings={settings}
                settingsError={settingsError}
                project={workspace.project}
                activePath={workspace.selectedPath}
                activeLine={activeLine}
                onOpenSettings={() => setSettingsOpen(true)}
              />
            ) : null}
            {panels.explorer ? (
              <Explorer
                project={workspace.project}
                tree={workspace.tree}
                loading={workspace.treeLoading}
                selectedPath={workspace.selectedPath}
                expanded={workspace.expanded}
                onToggleDir={workspace.toggleDir}
                onSelectFile={workspace.selectFile}
                onRefresh={() => void workspace.refresh()}
              />
            ) : null}
            <EditorArea
              project={workspace.project}
              openFiles={workspace.openFiles}
              selectedPath={workspace.selectedPath}
              file={workspace.file}
              loading={workspace.fileLoading}
              error={workspace.fileError}
              onActiveLine={setActiveLine}
              onSelectTab={workspace.selectFile}
              onCloseTab={workspace.closeFile}
              onRetry={() => {
                if (workspace.selectedPath) {
                  workspace.selectFile(workspace.selectedPath);
                }
              }}
            />
            {panels.theory ? (
              <TheoryPanel
                tree={workspace.tree}
                theoryPath={workspace.theoryPath}
                content={workspace.theoryFile?.content ?? null}
                loading={workspace.theoryLoading}
                error={workspace.theoryError}
                onSelect={workspace.selectTheory}
                onRetry={() => {
                  if (workspace.theoryPath) {
                    workspace.selectTheory(workspace.theoryPath);
                  }
                }}
              />
            ) : null}
          </main>
          <StatusBar
            project={workspace.project}
            activePath={workspace.file?.path ?? null}
            activeLine={activeLine}
            mode={bridge.mode}
          />
        </>
      )}
      <SettingsDialog
        open={settingsOpen}
        settings={settings}
        loadError={settingsError}
        onClose={closeSettings}
        onReload={() => void loadSettings()}
        onSave={async (input) => {
          if (!bridge) {
            throw new Error("桌面连接不可用");
          }
          const next = await bridge.updateSettings(input);
          setSettings(next);
          setSettingsError(null);
        }}
      />
    </div>
  );
}
