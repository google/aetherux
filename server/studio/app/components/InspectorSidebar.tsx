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

import {CompilerTab} from './inspector/CompilerTab';
import {ConsoleTab} from './inspector/ConsoleTab';
import {StateTab} from './inspector/StateTab';
import {TelemetryTab} from './inspector/TelemetryTab';
import {applyViewportScaling} from './viewportScaler';

/** Renders the right-hand inspector sidebar containing Console, Compiler, State, and Telemetry tabs. */
export function InspectorSidebar({
  rightDragX,
  activeTab,
  setActiveTab,
  compilerTabColor,
  compilerTabLabel,
  setIsRightCollapsed,
  logLevelFilter,
  setLogLevelFilter,
  allConsoleLogs,
  consoleLogs,
  applyConsoleLogFilter,
  clearConsoleLogs,
  compilerProfile,
  setCompilerProfile,
  forceRecompile,
  setForceRecompile,
  sourcePath,
  sourceRoot,
  cacheEpoch,
  setCacheEpoch,
  fetchCompilerDiagnostics,
  showFatal,
  setShowFatal,
  showErrors,
  setShowErrors,
  showWarnings,
  setShowWarnings,
  showSuggestions,
  setShowSuggestions,
  allCompilerDiagnostics,
  compilerDiagnostics,
  setCompilerDiagnostics,
  applyCompilerDiagnosticFilter,
  compilerReproCmd,
  setIsLeftCollapsed,
  setScrollToLine,
  stateMutations,
  setStateMutations,
  telemetryCacheTier,
  telemetryCacheDetail,
  telemetryCompileTime,
  telemetryCompileColor,
  telemetryLayoutNodes,
  telemetryNodesColor,
  telemetryPayloadEgress,
  telemetryEgressColor,
  telemetryPayloadDetail,
  telemetrySsrTime,
  telemetrySsrColor,
  telemetryClientHydration,
  telemetryHydrationColor,
  telemetryHydrationDetail,
  telemetryGlobalBundle,
}) {
  return (
    <VStack
      style={{
        width:
          (420 - rightDragX < 280
            ? 280
            : 420 - rightDragX > 720
              ? 720
              : 420 - rightDragX) + 'px',
        maxWidth: '100%',
        height: '100%',
        minHeight: 0,
        overflow: 'hidden',
        borderLeft: '1px solid var(--color-border)',
        backgroundColor: 'var(--studio-surface-panel)',
        flexShrink: 0,
      }}>
      {/* Pane Header with Semantic Underline Tabs */}
      <HStack
        role="tablist"
        aria-label="Studio Inspector Tabs"
        style={{
          alignItems: 'center',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          padding: '0 12px',
          minHeight: 36,
          borderBottom: '1px solid var(--color-border)',
          backgroundColor: 'var(--studio-surface-chrome)',
          flexShrink: 0,
        }}>
        <HStack
          style={{
            gap: 0,
            minHeight: 36,
            alignItems: 'center',
            flexWrap: 'wrap',
          }}>
          <Button
            role="tab"
            aria-selected={activeTab === 'logs'}
            size="xs"
            variant="ghost"
            style={{
              backgroundColor: 'transparent',
              color:
                activeTab === 'logs'
                  ? 'var(--color-text)'
                  : 'var(--color-text-muted)',
              border: 'none',
              borderRadius: 0,
              fontWeight: 600,
              fontSize: 11,
              padding: '0 10px',
              cursor: 'pointer',
              height: '100%',
              display: 'inline-flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'space-between',
            }}
            onClick={() => setActiveTab('logs')}>
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                height: '100%',
                fontSize: 11,
              }}>
              Console
            </span>
            <Box
              style={{
                height: 2,
                width: '100%',
                backgroundColor:
                  activeTab === 'logs'
                    ? 'var(--studio-tab-underline-active)'
                    : 'transparent',
              }}
            />
          </Button>

          <Button
            role="tab"
            aria-selected={activeTab === 'compiler'}
            size="xs"
            variant="ghost"
            style={{
              backgroundColor: 'transparent',
              color: compilerTabColor
                ? compilerTabColor
                : activeTab === 'compiler'
                  ? 'var(--color-text)'
                  : 'var(--color-text-muted)',
              border: 'none',
              borderRadius: 0,
              fontWeight: 600,
              fontSize: 11,
              padding: '0 10px',
              cursor: 'pointer',
              height: '100%',
              display: 'inline-flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'space-between',
            }}
            onClick={() => {
              setActiveTab('compiler');
              fetchCompilerDiagnostics();
            }}>
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 5,
                height: '100%',
                fontSize: 11,
              }}>
              {compilerTabLabel}
            </span>
            <Box
              style={{
                height: 2,
                width: '100%',
                backgroundColor:
                  activeTab === 'compiler'
                    ? compilerTabColor
                      ? compilerTabColor
                      : 'var(--studio-tab-underline-active)'
                    : 'transparent',
              }}
            />
          </Button>

          <Button
            role="tab"
            aria-selected={activeTab === 'state'}
            size="xs"
            variant="ghost"
            style={{
              backgroundColor: 'transparent',
              color:
                activeTab === 'state'
                  ? 'var(--color-text)'
                  : 'var(--color-text-muted)',
              border: 'none',
              borderRadius: 0,
              fontWeight: 600,
              fontSize: 11,
              padding: '0 10px',
              cursor: 'pointer',
              height: '100%',
              display: 'inline-flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'space-between',
            }}
            onClick={() => setActiveTab('state')}>
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                height: '100%',
                fontSize: 11,
              }}>
              State
            </span>
            <Box
              style={{
                height: 2,
                width: '100%',
                backgroundColor:
                  activeTab === 'state'
                    ? 'var(--studio-tab-underline-active)'
                    : 'transparent',
              }}
            />
          </Button>

          <Button
            role="tab"
            aria-selected={activeTab === 'telemetry'}
            size="xs"
            variant="ghost"
            style={{
              backgroundColor: 'transparent',
              color:
                activeTab === 'telemetry'
                  ? 'var(--color-text)'
                  : 'var(--color-text-muted)',
              border: 'none',
              borderRadius: 0,
              fontWeight: 600,
              fontSize: 11,
              padding: '0 10px',
              cursor: 'pointer',
              height: '100%',
              display: 'inline-flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'space-between',
            }}
            onClick={() => setActiveTab('telemetry')}>
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                height: '100%',
                fontSize: 11,
              }}>
              Telemetry
            </span>
            <Box
              style={{
                height: 2,
                width: '100%',
                backgroundColor:
                  activeTab === 'telemetry'
                    ? 'var(--studio-tab-underline-active)'
                    : 'transparent',
              }}
            />
          </Button>
        </HStack>

        <Button
          size="xs"
          variant="ghost"
          onClick={() => {
            setIsRightCollapsed(true);
            try {
              setTimeout(() => applyViewportScaling(), 50);
            } catch (e) {}
          }}
          style={{
            padding: '2px 4px',
            color: 'var(--color-text-muted)',
            flexShrink: 0,
          }}
          title="Collapse Inspector sidebar">
          ▶
        </Button>
      </HStack>

      {/* TAB 1: Console Panel (Persistent via visible={activeTab === 'logs'}) */}
      <ConsoleTab
        activeTab={activeTab}
        logLevelFilter={logLevelFilter}
        setLogLevelFilter={setLogLevelFilter}
        allConsoleLogs={allConsoleLogs}
        consoleLogs={consoleLogs}
        applyConsoleLogFilter={applyConsoleLogFilter}
        clearConsoleLogs={clearConsoleLogs}
      />

      {/* TAB 2: Compiler Diagnostics Panel (Persistent via visible={activeTab === 'compiler'}) */}
      <CompilerTab
        activeTab={activeTab}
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
      />

      {/* TAB 3: State Inspector Panel — Architectural Redesign Preview (Persistent via visible={activeTab === 'state'}) */}
      <StateTab
        activeTab={activeTab}
        stateMutations={stateMutations}
        setStateMutations={setStateMutations}
      />

      {/* TAB 4: Telemetry Panel (Persistent via visible={activeTab === 'telemetry'}) */}
      <TelemetryTab
        activeTab={activeTab}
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
    </VStack>
  );
}
