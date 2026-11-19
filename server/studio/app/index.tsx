// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

import {FileBrowserDialog} from './components/FileBrowserDialog';
import {InspectorSidebar} from './components/InspectorSidebar';
import {SimulatorWorkspace} from './components/SimulatorWorkspace';
import {SourceViewerPane} from './components/SourceViewerPane';
import {StudioHeader} from './components/StudioHeader';
import {
  computeCompilerTabStatus,
  enrichBrowseItems,
  filterConsoleLogsByLevel,
  filterDiagnosticsBySeverity,
  formatCompilerReproCmd,
  formatNowTime,
  mapBufferedServerLogs,
  normalizeAndSortDiagnostics,
  resolveStudioFileUrl,
} from './components/diagnostics';
import {
  applyViewportScaling,
  getGlobalWin,
  initStudioViewportScaler,
  syncBrowserUrlForFile,
} from './components/viewportScaler';

/** Route metadata for the Aether Studio developer workbench. */
export const metadata = {
  title: 'Aether Studio',
  description: 'Visual developer workbench for Aether applications',
  theme: 'dark',
  favicon: '/_aether/studio/images/favicon.ico',
};

/** Root application component for the Aether Studio 3-pane developer workbench. */
// tslint:disable-next-line:no-default-export
export default function AetherStudioApp() {
  const [studioTheme, setStudioTheme] = useStorage('dark');
  const {setTheme: setHostTheme} = useTheme('dark');
  const [viewportTheme, setViewportTheme] = useStorage('system');
  const [systemColorScheme, setSystemColorScheme] = useState('dark');
  const [activeTab, setActiveTab] = useStorage('logs');
  const [isLeftCollapsed, setIsLeftCollapsed] = useState(false);
  const [isRightCollapsed, setIsRightCollapsed] = useState(false);
  const [leftDragX, setLeftDragX] = useState(0);
  const [rightDragX, setRightDragX] = useState(0);
  const [sourcePath, setSourcePath] = useState('/index.tsx');
  const [viewportSrc, setViewportSrc] = useState('');
  const [sourceRoot, setSourceRoot] = useState('');
  const [scrollToLine, setScrollToLine] = useState(null);
  const [cacheEpoch, setCacheEpoch] = useState(0);
  const [storageResetEpoch, setStorageResetEpoch] = useState(0);
  const [showBrowseModal, setShowBrowseModal] = useState(false);
  const [browsePath, setBrowsePath] = useState('');
  const [browseItems, setBrowseItems] = useState([]);
  const [browseLoading, setBrowseLoading] = useState(false);
  const [browseError, setBrowseError] = useState('');

  // Right Sidebar Tab States
  const [logLevelFilter, setLogLevelFilter] = useState('all');
  const [allConsoleLogs, setAllConsoleLogs] = useState([
    {
      id: 'init_1',
      time: '00:00:00',
      level: 'INFO',
      tag: 'SYS',
      message:
        'Aether Developer Console initialized. Listening via viewport <iframe onMessage>.',
      file: '',
      lineno: 0,
      stack: '',
    },
  ]);
  const [consoleLogs, setConsoleLogs] = useState([
    {
      id: 'init_1',
      time: '00:00:00',
      level: 'INFO',
      tag: 'SYS',
      message:
        'Aether Developer Console initialized. Listening via viewport <iframe onMessage>.',
      file: '',
      lineno: 0,
      stack: '',
    },
  ]);

  const [compilerProfile, setCompilerProfile] = useStorage('parity');
  const [forceRecompile, setForceRecompile] = useStorage(false);
  const [showFatal, setShowFatal] = useState(true);
  const [showErrors, setShowErrors] = useState(true);
  const [showWarnings, setShowWarnings] = useState(true);
  const [showSuggestions, setShowSuggestions] = useState(true);
  const [allCompilerDiagnostics, setAllCompilerDiagnostics] = useState([]);
  const [compilerDiagnostics, setCompilerDiagnostics] = useState([]);
  const [compilerTabLabel, setCompilerTabLabel] = useState('Compiler');
  const [compilerTabColor, setCompilerTabColor] = useState('');
  const [compilerReproCmd, setCompilerReproCmd] = useState(
    'bin/aether build --src src/index.tsx --profile=parity',
  );

  const [stateMutations, setStateMutations] = useState([]);
  const [serverStatus, setServerStatus] = useState('active');

  const [telemetryCacheTier, setTelemetryCacheTier] = useState('Server LRU');
  const [telemetryCacheDetail, setTelemetryCacheDetail] = useState('Ready');
  const [telemetryCompileTime, setTelemetryCompileTime] = useState('-- ms');
  const [telemetryCompileColor, setTelemetryCompileColor] = useState(
    'var(--studio-telemetry-value)',
  );
  const [telemetrySsrTime, setTelemetrySsrTime] = useState('-- ms');
  const [telemetrySsrColor, setTelemetrySsrColor] = useState(
    'var(--studio-telemetry-value)',
  );
  const [telemetryPayloadEgress, setTelemetryPayloadEgress] = useState('-- KB');
  const [telemetryPayloadDetail, setTelemetryPayloadDetail] = useState(
    'HTML -- kb, JS -- kb',
  );
  const [telemetryGlobalBundle, setTelemetryGlobalBundle] = useState(
    'Global CSS -- kb, JS Bundle -- kb',
  );
  const [telemetryEgressColor, setTelemetryEgressColor] = useState(
    'var(--studio-telemetry-value)',
  );
  const [telemetryLayoutNodes, setTelemetryLayoutNodes] = useState('-- nodes');
  const [telemetryNodesColor, setTelemetryNodesColor] = useState(
    'var(--studio-telemetry-value)',
  );
  const [telemetryClientHydration, setTelemetryClientHydration] =
    useState('-- ms');
  const [telemetryHydrationDetail, setTelemetryHydrationDetail] = useState(
    'DOM -- ms, Bind -- ms',
  );
  const [telemetryHydrationColor, setTelemetryHydrationColor] = useState(
    'var(--studio-telemetry-value)',
  );

  const applyConsoleLogFilter = (logsList, levelFilter: string) => {
    setConsoleLogs(filterConsoleLogsByLevel(logsList, levelFilter));
  };

  const applyCompilerDiagnosticFilter = (
    diagsList,
    fatal: boolean,
    errors: boolean,
    warnings: boolean,
    suggestions: boolean,
    profOverride?: string,
    pathOverride?: string,
    rootOverride?: string,
  ) => {
    const sorted = normalizeAndSortDiagnostics(diagsList);
    const status = computeCompilerTabStatus(sorted);
    setCompilerTabLabel(status.label);
    setCompilerTabColor(status.color);
    setCompilerReproCmd(
      formatCompilerReproCmd(
        pathOverride || sourcePath || '/index.tsx',
        rootOverride || sourceRoot || '',
        profOverride || compilerProfile || 'parity',
      ),
    );
    setCompilerDiagnostics(
      filterDiagnosticsBySeverity(sorted, fatal, errors, warnings, suggestions),
    );
  };

  const appendConsoleLog = (
    level: string,
    tag: string,
    message: string,
    file?: string,
    lineno?: number,
    stack?: string,
  ) => {
    const entry = {
      id: String(Date.now()) + '_' + String(Math.random()),
      time: formatNowTime(),
      level: String(level || 'INFO').toUpperCase(),
      tag: tag || 'APP',
      message: String(message || ''),
      file: file || '',
      lineno: lineno || 0,
      stack: stack || '',
    };
    const next = [...(allConsoleLogs || []), entry].slice(-150);
    setAllConsoleLogs(next);
    applyConsoleLogFilter(next, logLevelFilter);
  };

  const syncBufferedLogs = async () => {
    try {
      const res = await fetch('/_aether/api/dev/logs?limit=100');
      if (!res.ok) return;
      const data = await res.json();
      const rawLogs = Array.isArray(data?.logs) ? data.logs : [];
      if (rawLogs.length > 0) {
        const mapped = mapBufferedServerLogs(rawLogs);
        setAllConsoleLogs(mapped);
        applyConsoleLogFilter(mapped, logLevelFilter);
      }
    } catch (e) {}
  };

  const clearConsoleLogs = async () => {
    setAllConsoleLogs([]);
    setConsoleLogs([]);
    try {
      await fetch('/_aether/api/dev/logs/clear', {method: 'POST'});
    } catch (e) {}
  };

  const ensureSourceRoot = async () => {
    const win = getGlobalWin();
    if (sourceRoot && win && win['__aeAppBasePath'] !== undefined) {
      return sourceRoot;
    }
    try {
      const res = await fetch('/_aether/api/dev/workspace/metadata');
      if (res.ok) {
        const meta = await res.json();
        if (win && meta.base_path !== undefined) {
          win['__aeAppBasePath'] = String(meta.base_path || '');
        }
        if (win && meta.default_path) {
          win['__aeAppDefaultPath'] = String(meta.default_path);
        }
        const root = meta.source_root || meta.workspace_root || '';
        if (root) {
          setSourceRoot(root);
          return root;
        }
      }
    } catch (e) {}
    return sourceRoot || '';
  };

  const fetchCompilerDiagnostics = async (
    targetPath?: string,
    profileOverride?: string,
    forceOverride?: boolean,
  ) => {
    const win = getGlobalWin();
    const reqId = win
      ? (win['__aeDiagReqSeq'] = (Number(win['__aeDiagReqSeq']) || 0) + 1)
      : 1;
    const rawTarget = targetPath || sourcePath || '/index.tsx';
    const cleanPath = rawTarget.split(/[?#]/)[0];
    const activeProf = profileOverride || compilerProfile || 'parity';
    const isForce =
      forceOverride !== undefined ? forceOverride : forceRecompile;
    const root = await ensureSourceRoot();
    if (win && win['__aeDiagReqSeq'] !== reqId) return;
    try {
      const url =
        '/_aether/api/dev/workspace/diagnostics?path=' +
        encodeURIComponent(cleanPath) +
        '&profile=' +
        encodeURIComponent(activeProf) +
        (isForce ? '&force=1' : '') +
        '&_t=' +
        String(Date.now());
      const res = await fetch(url);
      if (win && win['__aeDiagReqSeq'] !== reqId) return;
      if (res.ok) {
        const data = await res.json();
        if (win && win['__aeDiagReqSeq'] !== reqId) return;
        const diags = Array.isArray(data?.diagnostics)
          ? data.diagnostics
          : Array.isArray(data)
            ? data
            : [];
        const normalized = normalizeAndSortDiagnostics(diags);
        setAllCompilerDiagnostics(normalized);
        applyCompilerDiagnosticFilter(
          normalized,
          showFatal,
          showErrors,
          showWarnings,
          showSuggestions,
          activeProf,
          cleanPath,
          root,
        );
      }
    } catch (e) {}
  };

  const loadBrowseDirectory = async (dirPath: string) => {
    setShowBrowseModal(true);
    setBrowsePath(dirPath);
    setBrowseLoading(true);
    setBrowseError('');
    try {
      const res = await fetch(
        `/_aether/api/dev/workspace/files?mode=browse_dir&path=${encodeURIComponent(dirPath)}`,
      );
      if (!res.ok) {
        const err = await res.json();
        setBrowseError(err?.error || 'Failed to list directory.');
        setBrowseItems([]);
      } else {
        const rawItems = await res.json();
        setBrowseItems(enrichBrowseItems(rawItems));
      }
    } catch (e) {
      setBrowseError(e?.message || 'Failed to list directory.');
      setBrowseItems([]);
    }
    setBrowseLoading(false);
  };

  const initServerStatusMonitor = () => {
    try {
      if (typeof Aether?.subscribe === 'function') {
        Aether.subscribe('development', {
          onConnected: () => {
            setServerStatus('active');
          },
          onConnecting: () => {
            setServerStatus('connecting');
          },
          onError: () => {
            setServerStatus('offline');
          },
          onLayoutResponse: () => {
            setCacheEpoch((prev: number) => prev + 1);
            fetchCompilerDiagnostics(undefined, undefined, true);
          },
        });
      }
    } catch (e) {}
  };

  return (
    <VStack
      lang="en"
      dir="ltr"
      className={`studio-workbench studio-theme-${studioTheme === 'light' ? 'light' : 'dark'}`}
      data-studio-theme={studioTheme === 'light' ? 'light' : 'dark'}
      onAppear={() => {
        initStudioViewportScaler();
        syncBufferedLogs();
        initServerStatusMonitor();
        let initialDiagPath: string | undefined = undefined;
        try {
          const win = getGlobalWin();
          const search = win?.location?.search || '';
          const params = new URLSearchParams(search);
          const fileParam = params.get('file');
          if (fileParam) {
            const resolved = resolveStudioFileUrl(fileParam);
            setSourcePath(resolved.appRel);
            if (win && win['__aeAppBasePath'] !== undefined) {
              setViewportSrc(resolved.vpUrl);
            }
            initialDiagPath = resolved.appRel;
          } else {
            syncBrowserUrlForFile('/index.tsx', true);
          }
          if (win && !win['__aeStudioPopstateBound']) {
            win['__aeStudioPopstateBound'] = true;
            win.addEventListener('popstate', () => {
              try {
                const p = new URLSearchParams(win.location?.search || '');
                const f = p.get('file') || 'index.tsx';
                const resolvedF = resolveStudioFileUrl(f);
                setSourcePath(resolvedF.appRel);
                setViewportSrc(resolvedF.vpUrl);
                fetchCompilerDiagnostics(resolvedF.appRel);
              } catch (err) {}
            });
          }
        } catch (e) {}
        ensureSourceRoot().then(() => {
          try {
            const win = getGlobalWin();
            const bp =
              win && win['__aeAppBasePath'] !== undefined
                ? String(win['__aeAppBasePath'] || '')
                : '/_aether';
            const params = new URLSearchParams(win?.location?.search || '');
            const fileParam = params.get('file');
            const targetFile =
              fileParam ||
              (win && win['__aeAppDefaultPath']) ||
              '/index.tsx';
            const resolved = resolveStudioFileUrl(targetFile, bp);
            setSourcePath(resolved.appRel);
            setViewportSrc(resolved.vpUrl);
            fetchCompilerDiagnostics(resolved.appRel);
          } catch (e) {
            fetchCompilerDiagnostics(initialDiagPath);
          }
        });
        try {
          const effStudio = studioTheme === 'light' ? 'light' : 'dark';
          if (studioTheme !== effStudio) {
            setStudioTheme(effStudio);
          }
          setHostTheme(effStudio);

          const effViewport =
            viewportTheme === 'light' ||
            viewportTheme === 'dark' ||
            viewportTheme === 'system'
              ? viewportTheme
              : 'system';
          if (viewportTheme !== effViewport) {
            setViewportTheme(effViewport);
          }

          const win = getGlobalWin();
          const mql = win?.matchMedia
            ? win.matchMedia('(prefers-color-scheme: dark)')
            : null;
          if (mql) {
            setSystemColorScheme(mql.matches ? 'dark' : 'light');
            if (
              !win['__aeStudioMqlBound'] &&
              typeof mql.addEventListener === 'function'
            ) {
              win['__aeStudioMqlBound'] = true;
              mql.addEventListener('change', (ev) => {
                setSystemColorScheme(ev?.matches ? 'dark' : 'light');
              });
            }
          }
        } catch (e) {}
      }}
      style={{
        width: '100%',
        height: '100%',
        minHeight: 0,
        backgroundColor: 'var(--studio-surface-canvas)',
        color: 'var(--color-text)',
        overflow: 'hidden',
        fontFamily: 'var(--font-sans)',
      }}>
      {/* Top Header Region */}
      <StudioHeader
        studioTheme={studioTheme}
        setStudioTheme={setStudioTheme}
        setHostTheme={setHostTheme}
        serverStatus={serverStatus}
      />

      {/* 3-Column Workbench Split Body */}
      <HStack
        className="studio-workbench-body"
        style={{
          flex: 1,
          width: '100%',
          height: '100%',
          minHeight: 0,
          overflow: 'hidden',
        }}>
        {/* Left Sidebar Collapsed Rail */}
        <VStack
          visible={isLeftCollapsed}
          style={{
            width: 32,
            height: '100%',
            backgroundColor: 'var(--studio-surface-chrome)',
            borderRight: '1px solid var(--color-border)',
            alignItems: 'center',
            paddingTop: 8,
            gap: 12,
            flexShrink: 0,
          }}>
          <Button
            size="xs"
            variant="ghost"
            onClick={() => {
              setIsLeftCollapsed(false);
              try {
                setTimeout(() => applyViewportScaling(), 50);
              } catch (e) {}
            }}
            style={{
              padding: '2px 4px',
              color: 'var(--color-text-muted)',
            }}
            title="Expand Source Viewer">
            »
          </Button>
          <span
            style={{
              transform: 'rotate(90deg)',
              whiteSpace: 'nowrap',
              marginTop: 40,
              fontSize: 10,
              fontWeight: 700,
              letterSpacing: 1,
              color: 'var(--color-text-muted)',
              textTransform: 'uppercase',
              userSelect: 'none',
            }}>
            LAYOUT SOURCE
          </span>
        </VStack>

        {/* Left Sidebar: Source Viewer (540px) */}
        <Box
          className="studio-left-pane"
          visible={!isLeftCollapsed}
          style={{height: '100%', flexShrink: 0}}>
          <SourceViewerPane
            leftDragX={leftDragX}
            sourcePath={sourcePath}
            setSourcePath={setSourcePath}
            sourceRoot={sourceRoot}
            setSourceRoot={setSourceRoot}
            setIsLeftCollapsed={setIsLeftCollapsed}
            studioTheme={studioTheme}
            scrollToLine={scrollToLine}
            cacheEpoch={cacheEpoch}
            setCacheEpoch={setCacheEpoch}
            storageResetEpoch={storageResetEpoch}
            setStorageResetEpoch={setStorageResetEpoch}
            setStudioTheme={setStudioTheme}
            setViewportTheme={setViewportTheme}
            activeTab={activeTab}
            setActiveTab={setActiveTab}
            compilerProfile={compilerProfile}
            setCompilerProfile={setCompilerProfile}
            forceRecompile={forceRecompile}
            setForceRecompile={setForceRecompile}
            fetchCompilerDiagnostics={fetchCompilerDiagnostics}
            loadBrowseDirectory={loadBrowseDirectory}
          />
        </Box>

        {/* Left Splitter */}
        <Box
          className="studio-splitter studio-left-splitter"
          onDrag={(x: number) => setLeftDragX(x)}
          onDoubleTap={() => setLeftDragX(0)}
          style={{
            width: 4,
            cursor: 'col-resize',
            flexShrink: 0,
          }}
          title="Drag to resize • Double-click to reset width (540px)"
        />

        {/* Center Workspace: Simulator */}
        <SimulatorWorkspace
          viewportTheme={viewportTheme}
          setViewportTheme={setViewportTheme}
          systemColorScheme={systemColorScheme}
          viewportSrc={viewportSrc}
          sourcePath={sourcePath}
          setSourcePath={setSourcePath}
          compilerProfile={compilerProfile}
          forceRecompile={forceRecompile}
          cacheEpoch={cacheEpoch}
          storageResetEpoch={storageResetEpoch}
          setActiveTab={setActiveTab}
          fetchCompilerDiagnostics={fetchCompilerDiagnostics}
          appendConsoleLog={appendConsoleLog}
          stateMutations={stateMutations}
          setStateMutations={setStateMutations}
          setTelemetryCacheTier={setTelemetryCacheTier}
          setTelemetryCacheDetail={setTelemetryCacheDetail}
          setTelemetryCompileTime={setTelemetryCompileTime}
          setTelemetryCompileColor={setTelemetryCompileColor}
          setTelemetrySsrTime={setTelemetrySsrTime}
          setTelemetrySsrColor={setTelemetrySsrColor}
          setTelemetryPayloadEgress={setTelemetryPayloadEgress}
          setTelemetryEgressColor={setTelemetryEgressColor}
          setTelemetryPayloadDetail={setTelemetryPayloadDetail}
          setTelemetryGlobalBundle={setTelemetryGlobalBundle}
          setTelemetryLayoutNodes={setTelemetryLayoutNodes}
          setTelemetryNodesColor={setTelemetryNodesColor}
          setTelemetryClientHydration={setTelemetryClientHydration}
          setTelemetryHydrationDetail={setTelemetryHydrationDetail}
          setTelemetryHydrationColor={setTelemetryHydrationColor}
        />

        {/* Right Splitter */}
        <Box
          className="studio-splitter studio-right-splitter"
          onDrag={(x: number) => setRightDragX(x)}
          onDoubleTap={() => setRightDragX(0)}
          style={{
            width: 4,
            cursor: 'col-resize',
            flexShrink: 0,
          }}
          title="Drag to resize • Double-click to reset width (420px)"
        />

        {/* Right Sidebar: Inspector (420px) */}
        <Box
          className="studio-right-pane"
          visible={!isRightCollapsed}
          style={{height: '100%', flexShrink: 0}}>
          <InspectorSidebar
            rightDragX={rightDragX}
            activeTab={activeTab}
            setActiveTab={setActiveTab}
            compilerTabColor={compilerTabColor}
            compilerTabLabel={compilerTabLabel}
            setIsRightCollapsed={setIsRightCollapsed}
            logLevelFilter={logLevelFilter}
            setLogLevelFilter={setLogLevelFilter}
            allConsoleLogs={allConsoleLogs}
            consoleLogs={consoleLogs}
            applyConsoleLogFilter={applyConsoleLogFilter}
            clearConsoleLogs={clearConsoleLogs}
            compilerProfile={compilerProfile}
            setCompilerProfile={setCompilerProfile}
            forceRecompile={forceRecompile}
            setForceRecompile={setForceRecompile}
            sourcePath={sourcePath}
            sourceRoot={sourceRoot}
            cacheEpoch={cacheEpoch}
            setCacheEpoch={setCacheEpoch}
            fetchCompilerDiagnostics={fetchCompilerDiagnostics}
            showFatal={showFatal}
            setShowFatal={setShowFatal}
            showErrors={showErrors}
            setShowErrors={setShowErrors}
            showWarnings={showWarnings}
            setShowWarnings={setShowWarnings}
            showSuggestions={showSuggestions}
            setShowSuggestions={setShowSuggestions}
            allCompilerDiagnostics={allCompilerDiagnostics}
            compilerDiagnostics={compilerDiagnostics}
            setCompilerDiagnostics={setCompilerDiagnostics}
            applyCompilerDiagnosticFilter={applyCompilerDiagnosticFilter}
            compilerReproCmd={compilerReproCmd}
            setIsLeftCollapsed={setIsLeftCollapsed}
            setScrollToLine={setScrollToLine}
            stateMutations={stateMutations}
            setStateMutations={setStateMutations}
            telemetryCacheTier={telemetryCacheTier}
            telemetryCacheDetail={telemetryCacheDetail}
            telemetryCompileTime={telemetryCompileTime}
            telemetryCompileColor={telemetryCompileColor}
            telemetryLayoutNodes={telemetryLayoutNodes}
            telemetryNodesColor={telemetryNodesColor}
            telemetryPayloadEgress={telemetryPayloadEgress}
            telemetryEgressColor={telemetryEgressColor}
            telemetryPayloadDetail={telemetryPayloadDetail}
            telemetrySsrTime={telemetrySsrTime}
            telemetrySsrColor={telemetrySsrColor}
            telemetryClientHydration={telemetryClientHydration}
            telemetryHydrationColor={telemetryHydrationColor}
            telemetryHydrationDetail={telemetryHydrationDetail}
            telemetryGlobalBundle={telemetryGlobalBundle}
          />
        </Box>

        {/* Right Sidebar Collapsed Rail */}
        <VStack
          visible={isRightCollapsed}
          style={{
            width: 32,
            height: '100%',
            backgroundColor: 'var(--studio-surface-chrome)',
            borderLeft: '1px solid var(--color-border)',
            alignItems: 'center',
            paddingTop: 8,
            gap: 12,
            flexShrink: 0,
          }}>
          <Button
            size="xs"
            variant="ghost"
            onClick={() => {
              setIsRightCollapsed(false);
              try {
                setTimeout(() => applyViewportScaling(), 50);
              } catch (e) {}
            }}
            style={{
              padding: '2px 4px',
              color: 'var(--color-text-muted)',
            }}
            title="Expand Inspector Panel">
            «
          </Button>
          <span
            style={{
              transform: 'rotate(90deg)',
              whiteSpace: 'nowrap',
              marginTop: 32,
              fontSize: 10,
              fontWeight: 700,
              letterSpacing: 1,
              color: 'var(--color-text-muted)',
              textTransform: 'uppercase',
              userSelect: 'none',
            }}>
            INSPECTOR
          </span>
        </VStack>
      </HStack>

      {/* Workspace File Browser Modal Dialog */}
      <FileBrowserDialog
        showBrowseModal={showBrowseModal}
        setShowBrowseModal={setShowBrowseModal}
        browsePath={browsePath}
        browseLoading={browseLoading}
        browseError={browseError}
        browseItems={browseItems}
        loadBrowseDirectory={loadBrowseDirectory}
        setViewportSrc={setViewportSrc}
        setSourcePath={setSourcePath}
        fetchCompilerDiagnostics={fetchCompilerDiagnostics}
      />
    </VStack>
  );
}
