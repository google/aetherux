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

window.__ae_expr_manifest=Object.assign(window.__ae_expr_manifest||{},{
"a_7s2188":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["SimulatorWorkspace_0__textScale"] = (((s?.['$event.value'] ?? p?.['$event.value'] ?? p?.$event?.value ?? null)) || ("1.0")); }},
"a_8p1xzy":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["rightDragX"] = 0; }},
"a_GzsMbH":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["showBrowseModal"] = false; }},
"a_IiOn4u":(s,p,Aether)=>{if(window.Aether?.storage) { Aether.storage["activeTab"] = "logs"; }},
"a_OjJYCe":(s,p,Aether)=>{var sys = Aether && Aether.sys;if(window.Aether?.state) { Aether.state["_ae_snap_storage_studioTheme"] = ((Aether?.storage?.studioTheme ?? s?.['storage.studioTheme'] ?? null)); }; if(window.Aether?.storage) { Aether.storage["studioTheme"] = ((((s?._ae_snap_storage_studioTheme ?? p?._ae_snap_storage_studioTheme ?? null)) === ("light")) ? ("dark") : ("light")); }; if(window.Aether?.state) { Aether.state["sys.theme"] = ((((s?._ae_snap_storage_studioTheme ?? p?._ae_snap_storage_studioTheme ?? null)) === ("light")) ? ("dark") : ("light")); }},
"a_SMfB6S":(s,p,Aether)=>{{if(window.Aether?.state) { Aether.state["allConsoleLogs"] = JSON.parse("[]"); }; if(window.Aether?.state) { Aether.state["consoleLogs"] = JSON.parse("[]"); }; (() => { const __url = "/_aether/api/dev/logs/clear"; const __trusted = window.Aether?.isCurrentRouteTrusted?.() === true; if (!__trusted && !window.Aether?.isRpcAllowed?.(__url)) { console.warn('[Aether] server action blocked: untrusted routes may only call allowlisted endpoints'); return Promise.resolve(); } const __snap = {}; const __rollbackId = ""; if ((false || false) && window.Aether?.state && "") __snap[""] = Aether.state[""]; if (false && window.Aether?.state) { const __o = (undefined); if (__o !== null && typeof __o === 'object' && !Array.isArray(__o)) { for (const __k of Object.keys(__o)) { if (!(__k in __snap)) __snap[__k] = Aether.state[__k]; Aether.state[__k] = __o[__k]; } } else if ("" && __o !== undefined && __o !== '') { Aether.state[""] = __o; } } return fetch(__url, { ...(__trusted ? {} : { credentials: 'omit' }), method: "POST", headers: { ...(__rollbackId ? { 'X-Aether-Rollback-Id': __rollbackId } : {}) } }).then(r => { return r.text().then(__t => { try { return JSON.parse(__t); } catch { return __t; } }); }).then(data => { if (__rollbackId) window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); const __v = data; if (window.Aether?.state) { if ("") Aether.state[""] = __v; if ("") Aether.state[""] = __v; }  }).catch(err => { if (__rollbackId) { if (false) window.AetherPlugins?.entities?.store?.rollbackMutation?.(__rollbackId); else window.AetherPlugins?.entities?.store?.commitMutation?.(__rollbackId); } if (false && window.Aether?.state) { for (const __k of Object.keys(__snap)) Aether.state[__k] = __snap[__k]; } if ("" && window.Aether?.state) { const __f = Aether.actionFailure(err); Aether.state[""] = __f.message; Aether.state["" + '_status'] = __f.status; }  }); })()}},
"a_U0W3Ir":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["stateMutations"] = JSON.parse("[]"); }},
"a_VrLuxR":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["leftDragX"] = 0; }},
"a_WmEEhc":(s,p,Aether)=>{if(window.Aether?.storage) { Aether.storage["activeTab"] = "state"; }},
"a_ZUbPaE":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["InspectorSidebar_0__TelemetryTab_0__enablePrefetching"] = (Boolean((s?.['$event.checked'] ?? p?.['$event.checked'] ?? p?.$event?.checked ?? null))); }},
"a_oEf5N2":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["isLeftCollapsed"] = false; }; if(window.Aether?.state) { Aether.state["scrollToLine"] = ({line: ((p?.d?.lineNum ?? null)) || (1), column: ((p?.d?.colNum ?? null)) || (1), ts: Date.now()}); }},
"a_oK29Ss":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["logLevelFilter"] = ((s?.['$event.value'] ?? p?.['$event.value'] ?? p?.$event?.value ?? null)); }; if(window.Aether?.state) { Aether.state["consoleLogs"] = (((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((l) => (((s?.['$event.value'] ?? p?.['$event.value'] ?? p?.$event?.value ?? null)) === ("error")) ? ((((String(((l?.level)) || ("INFO")))?.toUpperCase()) === ("ERROR")) || (((String(((l?.level)) || ("INFO")))?.toUpperCase()) === ("FATAL"))) : ((((s?.['$event.value'] ?? p?.['$event.value'] ?? p?.$event?.value ?? null)) === ("warn")) ? ((((((String(((l?.level)) || ("INFO")))?.toUpperCase()) === ("WARN")) || (((String(((l?.level)) || ("INFO")))?.toUpperCase()) === ("WARNING"))) || (((String(((l?.level)) || ("INFO")))?.toUpperCase()) === ("ERROR"))) || (((String(((l?.level)) || ("INFO")))?.toUpperCase()) === ("FATAL"))) : ((((s?.['$event.value'] ?? p?.['$event.value'] ?? p?.$event?.value ?? null)) === ("info")) ? (((String(((l?.level)) || ("INFO")))?.toUpperCase()) !== ("DEBUG")) : (true)))) : [])((Array.isArray((s?.allConsoleLogs ?? p?.allConsoleLogs ?? null))) ? ((s?.allConsoleLogs ?? p?.allConsoleLogs ?? null)) : ([]))); }},
"a_shrOBP":(s,p,Aether)=>{if(window.Aether?.storage) { Aether.storage["viewportTheme"] = "light"; }},
"a_uFDqr2":(s,p,Aether)=>{if(window.Aether?.storage) { Aether.storage["activeTab"] = "telemetry"; }},
"a_vrND4e":(s,p,Aether)=>{if(window.Aether?.storage) { Aether.storage["viewportTheme"] = "system"; }},
"a_yZ26RI":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["isLeftCollapsed"] = true; }},
"a_z2r1kj":(s,p,Aether)=>{if(window.Aether?.storage) { Aether.storage["viewportTheme"] = "dark"; }},
"e_004STm":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) ? ("var(--studio-pill-bg-active)") : ("transparent")),
"e_0A97Ua":(s,p,Aether)=>(((__s)=>__s==="mixed"?__s:(__s===""||__s==="false"||__s==="0"||__s==="null"||__s==="undefined")?"false":"true")(String((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("compiler"))??"").trim())),
"e_0Sdcuq":(s,p)=>((((s?.serverStatus ?? p?.serverStatus ?? null)) === ("offline")) ? ("Server: Offline") : ((((s?.serverStatus ?? p?.serverStatus ?? null)) === ("connecting")) ? ("Server: Connecting") : ("Server: Active"))),
"e_179eXD":(s,p)=>((p?.d?.badgeBg ?? null)),
"e_2dMyAv":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) ? ("var(--studio-pill-border-active)") : ("transparent")),
"e_3NDxs8":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) ? ("var(--studio-pill-border-active)") : ("transparent")),
"e_3RyXqK":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#cbd5e1") : ("#334155")),
"e_3etNJj":(s,p)=>(((s?.SourceViewerPane_0__copiedSourcePath ?? p?.SourceViewerPane_0__copiedSourcePath ?? null)) ? ("Copied!") : ("Copy full filesystem path")),
"e_49nAUL":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("ios")) ? ("var(--studio-pill-border-active)") : ("transparent")),
"e_4eHlIu":(s,p,Aether)=>(({path: (s?.sourcePath ?? p?.sourcePath ?? null), theme: (Aether?.storage?.studioTheme ?? s?.['storage.studioTheme'] ?? null), scrollToLine: (s?.scrollToLine ?? p?.scrollToLine ?? null), diagnostics: null, cacheEpoch: (s?.cacheEpoch ?? p?.cacheEpoch ?? null)})),
"e_4pzxP6":(s,p,Aether)=>(("studio-workbench studio-theme-") + ((((Aether?.storage?.studioTheme ?? s?.['storage.studioTheme'] ?? null)) === ("light")) ? ("light") : ("dark"))),
"e_5CxySR":(s,p)=>(((s?.browseError ?? p?.browseError ?? null)) ? ("flex") : ("none")),
"e_5DjsPk":(s,p)=>((s?.showFatal ?? p?.showFatal ?? null)),
"e_5HWO5y":(s,p)=>((s?.telemetryNodesColor ?? p?.telemetryNodesColor ?? null)),
"e_5MiTVM":(s,p)=>{var item = p?.item;return ((item?.is_dir)) ? (("📁 ") + ((item?.name))) : (("📄 ") + ((item?.name)))},
"e_66XJj5":(s,p)=>((s?.telemetrySsrColor ?? p?.telemetrySsrColor ?? null)),
"e_69egUN":(s,p,Aether)=>(((s?.compilerTabColor ?? p?.compilerTabColor ?? null)) ? ((s?.compilerTabColor ?? p?.compilerTabColor ?? null)) : ((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("compiler")) ? ("var(--color-text)") : ("var(--color-text-muted)"))),
"e_6M64XT":(s,p)=>(((s?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? p?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? null)) ? ("Copied!") : ("Copy reproduction command")),
"e_6VuoXT":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#e2e8f0") : ("#1e293b")),
"e_6oi2nN":(s,p,Aether)=>((((Aether?.storage?.studioTheme ?? s?.['storage.studioTheme'] ?? null)) === ("light")) ? ("light") : ("dark")),
"e_7CM3Ak":(s,p,Aether)=>(((Aether?.storage?.compilerProfile ?? s?.['storage.compilerProfile'] ?? null)) || ("parity")),
"e_7GuRq8":(s,p)=>(((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((s?.stateMutations ?? p?.stateMutations ?? null)) || ([]))) === (0)) ? ("flex") : ("none")),
"e_7YQS5z":(s,p)=>(((p?.d?.isCopied ?? null)) ? ("none") : ("inline-block")),
"e_88Wm8q":(s,p)=>{var item = p?.item;return ((item?.isSupported)) ? ("pointer") : ("not-allowed")},
"e_89Gnt0":(s,p,Aether)=>((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("telemetry")) ? ("var(--studio-tab-underline-active)") : ("transparent")),
"e_8Al2Pi":(s,p)=>(((s?.InspectorSidebar_0__CompilerTab_0__copiedAllAiPrompt ?? p?.InspectorSidebar_0__CompilerTab_0__copiedAllAiPrompt ?? null)) ? ("✓ Copied All") : ("Copy All")),
"e_8xg38m":(s,p)=>((s?.SimulatorWorkspace_0__textScale ?? p?.SimulatorWorkspace_0__textScale ?? null)),
"e_9j2HdA":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("android")) ? ("var(--studio-pill-bg-active)") : ("transparent")),
"e_AiW50U":(s,p)=>(((p?.d?.compTag ?? null)) ? ("inline-block") : ("none")),
"e_BnFrh4":(s,p)=>(((s?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? p?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? null)) ? ("#22c55e") : ("var(--color-text-muted)")),
"e_BqqkXf":(s,p)=>((s?.isLeftCollapsed ?? p?.isLeftCollapsed ?? null)),
"e_CrsLJB":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) ? ("var(--studio-pill-bg-active)") : ("transparent")),
"e_Cv69Kb":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("mweb")) ? ("var(--studio-pill-border-active)") : ("transparent")),
"e_DAnLm9":(s,p)=>((s?.showSuggestions ?? p?.showSuggestions ?? null)),
"e_DTunOL":(s,p)=>(((p?.d?.isCopied ?? null)) ? ("inline-block") : ("none")),
"e_EEcxnz":(s,p,Aether)=>((((Aether?.storage?.studioTheme ?? s?.['storage.studioTheme'] ?? null)) === ("light")) ? ("/_aether/studio/images/aetherux_logo_black.svg") : ("/_aether/studio/images/aetherux_logo_white.svg")),
"e_ES3s0X":(s,p)=>(((s?.SourceViewerPane_0__cacheCleared ?? p?.SourceViewerPane_0__cacheCleared ?? null)) ? ("var(--color-success)") : ("var(--color-error)")),
"e_Flykj5":(s,p)=>(((s?.SimulatorWorkspace_0__autoFit ?? p?.SimulatorWorkspace_0__autoFit ?? null)) ? ("not-allowed") : ("pointer")),
"e_FnmSTz":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("mweb")) || (((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("dweb"))),
"e_GJ3cef":(s,p)=>(((((String(((p?.entry?.level ?? null)) || ("INFO")))?.toUpperCase()) === ("ERROR")) || (((String(((p?.entry?.level ?? null)) || ("INFO")))?.toUpperCase()) === ("FATAL"))) ? ("var(--color-error)") : (((((String(((p?.entry?.level ?? null)) || ("INFO")))?.toUpperCase()) === ("WARN")) || (((String(((p?.entry?.level ?? null)) || ("INFO")))?.toUpperCase()) === ("WARNING"))) ? ("var(--color-warning)") : ((((String(((p?.entry?.level ?? null)) || ("INFO")))?.toUpperCase()) === ("DEBUG")) ? ("var(--color-text-muted)") : ("var(--color-text)")))),
"e_H7yq4Z":(s,p)=>(((s?.SimulatorWorkspace_0__autoFit ?? p?.SimulatorWorkspace_0__autoFit ?? null)) ? ("hidden") : ("auto")),
"e_HElOTU":(s,p)=>(((s?.SourceViewerPane_0__copiedSourcePath ?? p?.SourceViewerPane_0__copiedSourcePath ?? null)) ? ("#22c55e") : ("var(--color-text-muted)")),
"e_IL8drT":(s,p,Aether)=>((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("compiler")) ? (((s?.compilerTabColor ?? p?.compilerTabColor ?? null)) ? ((s?.compilerTabColor ?? p?.compilerTabColor ?? null)) : ("var(--studio-tab-underline-active)")) : ("transparent")),
"e_JJzmvl":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) ? ("var(--studio-pill-text-active)") : ("var(--studio-pill-text)")),
"e_Juxf6s":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("mweb")) ? ("var(--studio-pill-text-active)") : ("var(--studio-pill-text)")),
"e_KQxQtv":(s,p)=>(((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((s?.consoleLogs ?? p?.consoleLogs ?? null)) || ([]))) === (0)) ? ("flex") : ("none")),
"e_KUfTx5":(s,p)=>((((s?.serverStatus ?? p?.serverStatus ?? null)) === ("offline")) ? ("#ef4444") : ((((s?.serverStatus ?? p?.serverStatus ?? null)) === ("connecting")) ? ("#f59e0b") : ("var(--studio-server-active-text)"))),
"e_Kisx9V":(s,p)=>((p?.d?.cardBorder ?? null)),
"e_LYEL74":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#ffffff") : ("#0f172a")),
"e_MWEoj9":(s,p)=>(((s?.SimulatorWorkspace_0__autoFit ?? p?.SimulatorWorkspace_0__autoFit ?? null)) ? ("true") : ("false")),
"e_MbihhI":(s,p)=>((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)),
"e_McF9XZ":(s,p,Aether)=>((((Aether?.storage?.studioTheme ?? s?.['storage.studioTheme'] ?? null)) === ("light")) ? ("☀️") : ("🌙")),
"e_MjgEp5":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("dweb")) ? ("var(--studio-pill-text-active)") : ("var(--studio-pill-text)")),
"e_NBisdO":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("ios")) ? ("var(--studio-pill-bg-active)") : ("transparent")),
"e_NJQyoS":(s,p,Aether)=>(((__s)=>__s==="mixed"?__s:(__s===""||__s==="false"||__s==="0"||__s==="null"||__s==="undefined")?"false":"true")(String((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("telemetry"))??"").trim())),
"e_NyUVhI":(s,p)=>((p?.d?.sevKey ?? null)),
"e_NyvniD":(s,p,Aether)=>(((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("state")),
"e_OXYsVC":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#475569") : ("#94a3b8")),
"e_Piooyk":(s,p,Aether)=>(((__s)=>__s==="mixed"?__s:(__s===""||__s==="false"||__s==="0"||__s==="null"||__s==="undefined")?"false":"true")(String((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("state"))??"").trim())),
"e_Q7NuL7":(s,p)=>(((s?.SourceViewerPane_0__cacheCleared ?? p?.SourceViewerPane_0__cacheCleared ?? null)) ? ("var(--color-success)") : ("var(--color-border)")),
"e_QmwbxK":(s,p)=>((s?.InspectorSidebar_0__TelemetryTab_0__enablePrefetching ?? p?.InspectorSidebar_0__TelemetryTab_0__enablePrefetching ?? null)),
"e_RKv0rV":(s,p)=>(((s?.browseLoading ?? p?.browseLoading ?? null)) ? ("flex") : ("none")),
"e_RVfTW0":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("dweb")) ? ("var(--studio-pill-border-active)") : ("transparent")),
"e_Snm87V":(s,p)=>((s?.SimulatorWorkspace_0__autoFit ?? p?.SimulatorWorkspace_0__autoFit ?? null)),
"e_SuMsk7":(s,p)=>(!((s?.isRightCollapsed ?? p?.isRightCollapsed ?? null))),
"e_SywKvl":(s,p)=>(((s?.SourceViewerPane_0__copiedSourcePath ?? p?.SourceViewerPane_0__copiedSourcePath ?? null)) ? ("inline-block") : ("none")),
"e_T0ZDv3":(s,p)=>((s?.SimulatorWorkspace_0__viewportScale ?? p?.SimulatorWorkspace_0__viewportScale ?? null)),
"e_T1yhpu":(s,p)=>(((p?.d?.suggestionText ?? null)) ? ("block") : ("none")),
"e_T2e5sf":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("dweb")) ? ("flex") : ("none")),
"e_T3K73B":(s,p)=>(((s?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? p?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? null)) ? ("inline-block") : ("none")),
"e_UBVssl":(s,p,Aether)=>(((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("logs")),
"e_UHlVEf":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("dweb")) ? ("var(--studio-pill-bg-active)") : ("transparent")),
"e_Vgitdr":(s,p,Aether)=>(((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("telemetry")),
"e_VkB7fG":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("ios")) ? ("var(--studio-pill-text-active)") : ("var(--studio-pill-text)")),
"e_WV1Dhz":(s,p)=>((p?.d?.badgeFg ?? null)),
"e_WW60On":(s,p)=>(((s?.SimulatorWorkspace_0__autoFit ?? p?.SimulatorWorkspace_0__autoFit ?? null)) ? ("var(--color-text-disabled)") : ("var(--color-text-muted)")),
"e_X68B9N":(s,p,Aether)=>((((Aether?.storage?.studioTheme ?? s?.['storage.studioTheme'] ?? null)) === ("light")) ? ("Studio theme: Light (click to switch Studio to Dark mode)") : ("Studio theme: Dark (click to switch Studio to Light mode)")),
"e_XlvGaV":(s,p)=>(((s?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? p?.InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd ?? null)) ? ("none") : ("inline-block")),
"e_XsU36O":(s,p,Aether)=>((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("logs")) ? ("var(--studio-tab-underline-active)") : ("transparent")),
"e_XwIbOh":(s,p)=>((("Live Viewport State Mutations (") + (((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((s?.stateMutations ?? p?.stateMutations ?? null)) || ([])))) + (")")),
"e_YpygVT":(s,p)=>(((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((s?.allCompilerDiagnostics ?? p?.allCompilerDiagnostics ?? null)) || ([]))) > (0)) ? ("flex") : ("none")),
"e_alrzVd":(s,p)=>(((s?.SourceViewerPane_0__cacheCleared ?? p?.SourceViewerPane_0__cacheCleared ?? null)) ? ("✓ Cache Cleared") : ("🧹 Reset Cache")),
"e_axEc38":(s,p)=>{return ("https://www.aether.dev") + ((((s?.sourcePath ?? p?.sourcePath ?? null)) === ("/index.tsx")) ? ("/") : ((s?.sourcePath ?? p?.sourcePath ?? null)))
},
"e_bkNKOi":(s,p)=>((s?.isRightCollapsed ?? p?.isRightCollapsed ?? null)),
"e_dLpCcY":(s,p,Aether)=>(((__s)=>__s==="mixed"?__s:(__s===""||__s==="false"||__s==="0"||__s==="null"||__s==="undefined")?"false":"true")(String((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("logs"))??"").trim())),
"e_eKYxyj":(s,p,Aether)=>(((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("compiler")),
"e_f47ZE7":(s,p,Aether)=>((Aether?.storage?.forceRecompile ?? s?.['storage.forceRecompile'] ?? null)),
"e_fG8qdT":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("mweb")) ? ("#f8fafc") : ("#ffffff")) : ("#0f172a")),
"e_fVDqs9":(s,p)=>((s?.telemetryHydrationColor ?? p?.telemetryHydrationColor ?? null)),
"e_fYI6Xo":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#f8fafc") : ("#0f172a")),
"e_fZDyA2":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("android")) ? ("var(--studio-pill-text-active)") : ("var(--studio-pill-text)")),
"e_fq8an2":(s,p)=>(((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("ios")),
"e_ftGefa":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("mweb")) ? ("var(--studio-pill-bg-active)") : ("transparent")),
"e_fzzmDd":(s,p)=>(((s?.SimulatorWorkspace_0__autoFit ?? p?.SimulatorWorkspace_0__autoFit ?? null)) ? ("center") : ("flex-start")),
"e_gCHy2P":(s,p)=>((s?.viewportSrc ?? p?.viewportSrc ?? null)),
"e_hbbiUv":(s,p)=>((s?.showBrowseModal ?? p?.showBrowseModal ?? null)),
"e_hpFBJU":(s,p)=>((p?.d?.cardBg ?? null)),
"e_iKA8Zs":(s,p)=>(((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((s?.compilerDiagnostics ?? p?.compilerDiagnostics ?? null)) || ([]))) === (0)) ? ("block") : ("none")),
"e_iWGYiE":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("android")) || (((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("mweb"))),
"e_il8FPH":(s,p)=>((s?.showWarnings ?? p?.showWarnings ?? null)),
"e_iz0Eju":(s,p)=>{var item = p?.item;return ((item?.isSupported)) ? (1) : (0.4)},
"e_j38CFK":(s,p,Aether)=>((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("logs")) ? ("var(--color-text)") : ("var(--color-text-muted)")),
"e_kSZMvH":(s,p)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("android")) ? ("var(--studio-pill-border-active)") : ("transparent")),
"e_kThvIj":(s,p)=>((s?.InspectorSidebar_0__TelemetryTab_0__servingMode ?? p?.InspectorSidebar_0__TelemetryTab_0__servingMode ?? null)),
"e_lgJOIr":(s,p)=>{var item = p?.item;return ((item?.is_dir)) ? ("#38bdf8") : (((item?.isSupported)) ? ("#34d399") : ("var(--color-text-muted)"))},
"e_ll5yJ8":(s,p)=>((s?.telemetryEgressColor ?? p?.telemetryEgressColor ?? null)),
"e_lnYR4Q":(s,p)=>(((s?.SimulatorWorkspace_0__autoFit ?? p?.SimulatorWorkspace_0__autoFit ?? null)) ? ("hidden") : ("visible")),
"e_mdEtl9":(s,p)=>(((((540) + ((s?.leftDragX ?? p?.leftDragX ?? null))) < (280)) ? (280) : ((((540) + ((s?.leftDragX ?? p?.leftDragX ?? null))) > (900)) ? (900) : ((540) + ((s?.leftDragX ?? p?.leftDragX ?? null))))) + ("px")),
"e_ninps7":(s,p,Aether)=>((((s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null)) === ("mweb")) ? ("transparent") : (((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#e2e8f0") : ("#1e293b"))),
"e_oAkANv":(s,p)=>(((p?.d?.nodeTag ?? null)) ? ("inline-block") : ("none")),
"e_oajnET":(s,p)=>((s?.logLevelFilter ?? p?.logLevelFilter ?? null)),
"e_pT3eTK":(s,p,Aether)=>(({theme: (Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null), platform: (s?.SimulatorWorkspace_0__activePlatform ?? p?.SimulatorWorkspace_0__activePlatform ?? null), scale: (s?.SimulatorWorkspace_0__textScale ?? p?.SimulatorWorkspace_0__textScale ?? null), fontScale: (s?.SimulatorWorkspace_0__textScale ?? p?.SimulatorWorkspace_0__textScale ?? null), profile: (Aether?.storage?.compilerProfile ?? s?.['storage.compilerProfile'] ?? null), forceRecompile: (Aether?.storage?.forceRecompile ?? s?.['storage.forceRecompile'] ?? null), cacheEpoch: (s?.cacheEpoch ?? p?.cacheEpoch ?? null), storageResetEpoch: (s?.storageResetEpoch ?? p?.storageResetEpoch ?? null)})),
"e_pjw9LY":(s,p)=>(((s?.browsePath ?? p?.browsePath ?? null)) ? ("flex") : ("none")),
"e_qwgKDz":(s,p)=>(((((420) - ((s?.rightDragX ?? p?.rightDragX ?? 0))) < (280)) ? (280) : ((((420) - ((s?.rightDragX ?? p?.rightDragX ?? 0))) > (720)) ? (720) : ((420) - ((s?.rightDragX ?? p?.rightDragX ?? 0))))) + ("px")),
"e_r2cD3N":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#ffffff") : ("#090d16")),
"e_rH1rbQ":(s,p)=>(((p?.d?.isCopied ?? null)) ? ("#22c55e") : ("var(--color-text-muted)")),
"e_rX48wc":(s,p,Aether)=>((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("state")) ? ("var(--studio-tab-underline-active)") : ("transparent")),
"e_rvNisS":(s,p)=>(!((s?.isLeftCollapsed ?? p?.isLeftCollapsed ?? null))),
"e_ryssf0":(s,p)=>(((!((s?.browseLoading ?? p?.browseLoading ?? null))) && ((s?.browsePath ?? p?.browsePath ?? null))) ? ("flex") : ("none")),
"e_sQP0lx":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("dark")) ? ("var(--studio-pill-border-active)") : ("transparent")),
"e_tShJ0A":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("dark")) ? ("var(--studio-pill-bg-active)") : ("transparent")),
"e_tX7rNi":(s,p,Aether)=>((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("telemetry")) ? ("var(--color-text)") : ("var(--color-text-muted)")),
"e_tthv4W":(s,p,Aether)=>((((Aether?.storage?.activeTab ?? s?.['storage.activeTab'] ?? null)) === ("state")) ? ("var(--color-text)") : ("var(--color-text-muted)")),
"e_uaGAFG":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("dark")) ? ("var(--studio-pill-text-active)") : ("var(--studio-pill-text)")),
"e_uwcFwQ":(s,p)=>((((s?.serverStatus ?? p?.serverStatus ?? null)) === ("offline")) ? ("rgba(239, 68, 68, 0.14)") : ((((s?.serverStatus ?? p?.serverStatus ?? null)) === ("connecting")) ? ("rgba(245, 158, 11, 0.14)") : ("var(--studio-server-active-bg)"))),
"e_vV8eTe":(s,p,Aether)=>((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) ? ("var(--studio-pill-text-active)") : ("var(--studio-pill-text)")),
"e_vtAVwA":(s,p)=>((s?.telemetryCompileColor ?? p?.telemetryCompileColor ?? null)),
"e_xsnwyG":(s,p,Aether)=>(((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("light")) || ((((Aether?.storage?.viewportTheme ?? s?.['storage.viewportTheme'] ?? null)) === ("system")) && (((s?.systemColorScheme ?? p?.systemColorScheme ?? null)) === ("light")))) ? ("#0f172a") : ("#f8fafc")),
"e_yJ95YT":(s,p)=>((s?.showErrors ?? p?.showErrors ?? null)),
"e_yrSZst":(s,p)=>(((s?.SourceViewerPane_0__copiedSourcePath ?? p?.SourceViewerPane_0__copiedSourcePath ?? null)) ? ("none") : ("inline-block")),
"s_0S2Xql":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const checked = event?.target?.checked ?? !Aether.read("SimulatorWorkspace_0__autoFit");
Aether.write("SimulatorWorkspace_0__autoFit", checked);
try {
  Aether.helpers.applyViewportScaling(undefined, checked, checked ? undefined : Aether.read("SimulatorWorkspace_0__viewportScale"));
} catch (err) {}}},
"s_0h46Ql":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};{try {
  const srcArg = Aether.helpers.formatCleanSrcArg(Aether.read("sourcePath"), Aether.read("sourceRoot"), false);
  const cmd = "bin/aether build --src " + srcArg + " --profile=" + (Aether.read("storage.compilerProfile") || "parity");
  Aether.clipboard.writeText(cmd);
  Aether.write("InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd", true);
  setTimeout(() => Aether.write("InspectorSidebar_0__CompilerTab_0__copiedCompilerCmd", false), 1500);
} catch (e) {}}},
"s_2cJHH9":function(__ae_state,__ae_props,Aether,__ae_event){var idx = __ae_props?.idx;{const idx = Aether.read("browsePath").lastIndexOf("/");
const parentPath = idx >= 0 ? Aether.read("browsePath").slice(0, idx) : "";
Aether.helpers.loadBrowseDirectory(parentPath)}},
"s_3OnL3z":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const msg = event?.data;
if (!msg) return;
if (msg.type === "editor:status") {
  if ((status) => {
    Aether.write("SourceViewerPane_0__editorStatus", status);
  }) {
    ((status) => {
      Aether.write("SourceViewerPane_0__editorStatus", status);
    })(msg.statusText || "");
  }
  if (msg.resolvedPath && ((resolvedPath) => {
    if (resolvedPath) {
      if (resolvedPath !== Aether.read("sourcePath")) {
        Aether.write("sourcePath", resolvedPath);
      }
      Aether.helpers.syncBrowserUrlForFile(resolvedPath, true);
    }
  })) {
    ((resolvedPath) => {
      if (resolvedPath) {
        if (resolvedPath !== Aether.read("sourcePath")) {
          Aether.write("sourcePath", resolvedPath);
        }
        Aether.helpers.syncBrowserUrlForFile(resolvedPath, true);
      }
    })(msg.resolvedPath);
  }
}}},
"s_3aw3qc":async function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};{(async () => {
  let root = Aether.read("sourceRoot");
  if (!root) {
    try {
      const res = await fetch("/_aether/api/dev/workspace/metadata");
      if (res.ok) {
        const meta = await res.json();
        root = meta.source_root || meta.workspace_root || "";
        if (root) {
          Aether.write("sourceRoot", root);
        }
      }
    } catch (e) {}
  }
  const rel = (Aether.read("sourcePath") || "").trim().replace(/^\/+/, "");
  const fullServerPath = root ? `${root.replace(/\/+$/, "")}/${rel}` : rel;
  Aether.clipboard.writeText(fullServerPath);
  Aether.write("SourceViewerPane_0__copiedSourcePath", true);
  setTimeout(() => {
    Aether.write("SourceViewerPane_0__copiedSourcePath", false);
  }, 3e3);
})()}},
"s_AxFVmD":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};var d = __ae_props?.d;var item = __ae_props?.item;{try {
  const singlePrompt = Aether.helpers.formatSingleDiagnosticAiPrompt(d, Aether.read("sourcePath"), Aether.read("sourceRoot"), Aether.read("storage.compilerProfile"));
  Aether.clipboard.writeText(singlePrompt);
  const targetId = d?.diagId;
  if (targetId) {
    const current = Aether.read("compilerDiagnostics") || [];
    Aether.write("compilerDiagnostics", current.map((item) => item?.diagId === targetId ? {
      ...item,
      isCopied: true
    } : item));
    setTimeout(() => {
      const latest = Aether.read("compilerDiagnostics") || [];
      Aether.write("compilerDiagnostics", latest.map((item) => item?.diagId === targetId ? {
        ...item,
        isCopied: false
      } : item));
    }, 3e3);
  }
} catch (e) {}}},
"s_LdVkWL":function(__ae_state,__ae_props,Aether,__ae_event){Aether.write("storage.activeTab", "compiler");
Aether.helpers.fetchCompilerDiagnostics()},
"s_Lg2gnE":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const nextVal = Boolean(event.target.checked);
Aether.write("showWarnings", nextVal);
Aether.helpers.applyCompilerDiagnosticFilter(Aether.read("allCompilerDiagnostics"), Aether.read("showFatal"), Aether.read("showErrors"), nextVal, Aether.read("showSuggestions"))}},
"s_QI6aLf":async function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};{(async () => {
  const savedTab = Aether.read("storage.activeTab") || "logs";
  const savedProfile = Aether.read("storage.compilerProfile") || "parity";
  const savedForce = Boolean(Aether.read("storage.forceRecompile"));
  clearStorage();
  clearSession();
  Aether.write("storage.studioTheme", "dark");
  Aether.write("storage.viewportTheme", "system");
  Aether.write("storage.activeTab", savedTab);
  Aether.write("storage.compilerProfile", savedProfile);
  Aether.write("storage.forceRecompile", savedForce);
  try {
    await fetch("/_aether/dev/api/cache/clear", { method: "POST" });
  } catch (e) {}
  Aether.write("storageResetEpoch", (Aether.read("storageResetEpoch") || 0) + 1);
  Aether.write("cacheEpoch", (Aether.read("cacheEpoch") || 0) + 1);
  Aether.helpers.fetchCompilerDiagnostics(Aether.read("sourcePath"), savedProfile, true);
  Aether.write("SourceViewerPane_0__cacheCleared", true);
  console.log("[CACHE] Cleared storage, session, and server cache");
  setTimeout(() => Aether.write("SourceViewerPane_0__cacheCleared", false), 3e3);
})()}},
"s_RL2xiZ":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};{try {
  const prompt = Aether.helpers.formatAllDiagnosticsAiPrompt(Aether.read("sourcePath"), Aether.read("sourceRoot"), Aether.read("storage.compilerProfile"), Aether.read("compilerDiagnostics"), Aether.read("showFatal"), Aether.read("showErrors"), Aether.read("showWarnings"), Aether.read("showSuggestions"));
  Aether.clipboard.writeText(prompt);
  Aether.write("InspectorSidebar_0__CompilerTab_0__copiedAllAiPrompt", true);
  setTimeout(() => Aether.write("InspectorSidebar_0__CompilerTab_0__copiedAllAiPrompt", false), 1500);
} catch (e) {}}},
"s_Uioz1I":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const nextVal = Boolean(event.target.checked);
Aether.write("showSuggestions", nextVal);
Aether.helpers.applyCompilerDiagnosticFilter(Aether.read("allCompilerDiagnostics"), Aether.read("showFatal"), Aether.read("showErrors"), Aether.read("showWarnings"), nextVal)}},
"s_XpKdQV":function(__ae_state,__ae_props,Aether,__ae_event){{if ((__ae_props?.item?.is_dir ?? __ae_props?.is_dir)) {
  Aether.helpers.loadBrowseDirectory((__ae_props?.item?.path ?? __ae_props?.path));
} else if ((__ae_props?.item?.isSupported ?? __ae_props?.isSupported)) {
  const resolved = Aether.helpers.resolveStudioFileUrl((__ae_props?.item?.path ?? __ae_props?.path));
  Aether.write("viewportSrc", resolved.vpUrl);
  Aether.write("sourcePath", resolved.appRel);
  Aether.helpers.fetchCompilerDiagnostics(resolved.appRel);
  Aether.helpers.syncBrowserUrlForFile(resolved.appRel, false);
  Aether.write("showBrowseModal", false);
}}},
"s_Zu9ReT":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const val = event?.target?.value || "1.0";
Aether.write("SimulatorWorkspace_0__autoFit", false);
Aether.write("SimulatorWorkspace_0__viewportScale", val);
try {
  Aether.helpers.applyViewportScaling(undefined, false, val);
} catch (err) {}}},
"s_aYD9xr":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;var d = __ae_props?.d;{const msg = event?.data;
if (!msg || typeof msg !== "object") return;
if (msg.type === "AE_NAVIGATE") {
  const raw = !msg.isSubroute ? msg.file || msg.route || "" : "";
  if (raw) {
    const withSlash = raw.startsWith("/") ? raw : "/" + raw;
    const normalized = withSlash === "/_aether" || withSlash === "/_aether/" ? "/" : withSlash.startsWith("/_aether/") ? withSlash.slice("/_aether".length) : withSlash;
    const nextPath = normalized === "/" ? "/index.tsx" : normalized;
    const cleanNext = (nextPath === "/" ? "/index" : nextPath).replace(/\.(tsx|ts|jsx|js|kt|kts|swift|dart|md|markdown|html)$/, "").replace(/\/index$/, "");
    const cleanCurr = (Aether.read("sourcePath") === "/" ? "/index" : Aether.read("sourcePath")).replace(/\.(tsx|ts|jsx|js|kt|kts|swift|dart|md|markdown|html)$/, "").replace(/\/index$/, "");
    if (cleanNext !== cleanCurr) {
      Aether.write("sourcePath", nextPath);
      Aether.helpers.fetchCompilerDiagnostics(nextPath);
      Aether.helpers.syncBrowserUrlForFile(nextPath, false);
    }
    if (Array.isArray(msg.diagnostics)) {
      const hasFatalOrErr = msg.diagnostics.some((d) => {
        const s = String(d?.severity || "").toLowerCase();
        return s === "fatal" || s === "error";
      });
      if (hasFatalOrErr) {
        Aether.write("storage.activeTab", "compiler");
      }
    }
  }
  if (msg.cacheTier) {
    Aether.write("telemetryCacheTier", String(msg.cacheTier));
  }
} else if (msg.type === "AE_CLIENT_LOG_ENTRY" && msg.entry) {
  const ent = msg.entry;
  Aether.helpers.appendConsoleLog(ent.level || "INFO", ent.tag || "CLIENT", ent.message || "", ent.file || "", ent.lineno || 0, ent.stack || "");
} else if (msg.type === "AE_LOG") {
  Aether.helpers.appendConsoleLog("INFO", "LOG", msg.message || "");
} else if (msg.type === "AE_STATE_CHANGED") {
  const detailStr = typeof msg.detail === "string" ? msg.detail : JSON.stringify(msg.detail || msg);
  const mutEntry = {
    id: "mut_" + String(Date.now()) + "_" + String(Math.random()),
    time: Aether.helpers.formatNowTime(),
    summary: detailStr
  };
  Aether.write("stateMutations", [...Aether.read("stateMutations") || [], mutEntry].slice(-50));
  Aether.helpers.appendConsoleLog("INFO", "STATE", detailStr);
} else if (msg.type === "AE_TELEMETRY") {
  const p = msg.payload || msg.telemetry || {};
  if (p.cacheStatus?.tier) {
    Aether.write("telemetryCacheTier", String(p.cacheStatus.tier));
  }
  if (p.cacheStatus?.detail) {
    Aether.write("telemetryCacheDetail", String(p.cacheStatus.detail));
  }
  if (p.timings && typeof p.timings === "object") {
    const timings = p.timings;
    const compileMs = typeof timings.compile?.dur === "number" ? timings.compile.dur : 0;
    Aether.write("telemetryCompileTime", compileMs.toFixed(2) + " ms");
    Aether.write("telemetryCompileColor", compileMs > 50 ? "#ef4444" : compileMs >= 15 ? "#f59e0b" : "var(--studio-telemetry-value)");
    const ssrMs = typeof timings.ssr?.dur === "number" ? timings.ssr.dur : 0;
    Aether.write("telemetrySsrTime", ssrMs.toFixed(2) + " ms");
    Aether.write("telemetrySsrColor", ssrMs > 20 ? "#ef4444" : ssrMs >= 5 ? "#f59e0b" : "var(--studio-telemetry-value)");
  }
  if (typeof p.egressBytes === "number" && p.egressBytes > 0) {
    const kbNum = p.egressBytes / 1024;
    Aether.write("telemetryPayloadEgress", kbNum.toFixed(1) + " KB");
    Aether.write("telemetryEgressColor", kbNum > 75 ? "#ef4444" : kbNum >= 25 ? "#f59e0b" : "var(--studio-telemetry-value)");
    const rHtml = typeof p.routeHtmlBytes === "number" ? p.routeHtmlBytes : p.egressBytes;
    const rCss = typeof p.routeCssBytes === "number" ? p.routeCssBytes : 0;
    const rJs = typeof p.routeJsBytes === "number" ? p.routeJsBytes : 0;
    const htmlKb = (rHtml / 1024).toFixed(1);
    const jsKb = (rJs / 1024).toFixed(1);
    if (rCss > 0) {
      const cssKb = (rCss / 1024).toFixed(1);
      Aether.write("telemetryPayloadDetail", "HTML " + htmlKb + " kb, CSS " + cssKb + " kb, JS " + jsKb + " kb");
    } else {
      Aether.write("telemetryPayloadDetail", "HTML " + htmlKb + " kb, JS " + jsKb + " kb");
    }
    const rawGlobalCss = p.inlinedCssBytes || 0;
    const rawGlobalJs = p.inlinedJsBytes || 0;
    if (rawGlobalCss > 0 || rawGlobalJs > 0) {
      const gCssKb = (rawGlobalCss / 1024).toFixed(1);
      const gJsKb = (rawGlobalJs / 1024).toFixed(1);
      Aether.write("telemetryGlobalBundle", "Global CSS " + gCssKb + " kb, JS Bundle " + gJsKb + " kb");
    }
  }
  if (typeof p.nodeCount === "number") {
    const depth = typeof p.treeDepth === "number" ? p.treeDepth : 0;
    const depthSuffix = depth > 0 ? " (depth " + String(depth) + ")" : "";
    Aether.write("telemetryLayoutNodes", String(p.nodeCount) + " nodes" + depthSuffix);
    Aether.write("telemetryNodesColor", p.nodeCount > 1200 || depth > 32 ? "#ef4444" : p.nodeCount >= 500 || depth >= 20 ? "#f59e0b" : "var(--studio-telemetry-value)");
  }
  if (p.metrics) {
    const hasRender = typeof p.metrics.renderDurationMs === "number";
    const hasAct = typeof p.metrics.activationDurationMs === "number";
    if (hasRender || hasAct) {
      const renderMs = hasRender ? p.metrics.renderDurationMs : 0;
      const actMs = hasAct ? p.metrics.activationDurationMs : 0;
      const totalHydrationMs = renderMs + actMs;
      Aether.write("telemetryClientHydration", totalHydrationMs.toFixed(2) + " ms");
      Aether.write("telemetryHydrationDetail", "DOM " + renderMs.toFixed(2) + " ms, Bind " + actMs.toFixed(2) + " ms");
      Aether.write("telemetryHydrationColor", totalHydrationMs > 50 ? "#ef4444" : totalHydrationMs >= 16 ? "#f59e0b" : "var(--studio-telemetry-value)");
    }
  }
}}},
"s_bnV7Ou":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};Aether.write("isRightCollapsed", true);
try {
  setTimeout(() => Aether.helpers.applyViewportScaling(), 50);
} catch (e) {}},
"s_dfpMi7":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};Aether.write("SimulatorWorkspace_0__activePlatform", "ios");
try {
  Aether.helpers.applyViewportScaling("ios");
} catch (e) {}},
"s_du1V1u":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const nextProf = event.target.value;
Aether.write("storage.compilerProfile", nextProf);
Aether.helpers.fetchCompilerDiagnostics(Aether.read("sourcePath"), nextProf, Aether.read("storage.forceRecompile"))}},
"s_eXxPZ2":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const nextVal = Boolean(event.target.checked);
Aether.write("showFatal", nextVal);
Aether.helpers.applyCompilerDiagnosticFilter(Aether.read("allCompilerDiagnostics"), nextVal, Aether.read("showErrors"), Aether.read("showWarnings"), Aether.read("showSuggestions"))}},
"s_fFoOIR":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};Aether.write("SimulatorWorkspace_0__activePlatform", "dweb");
try {
  Aether.helpers.applyViewportScaling("dweb");
} catch (e) {}},
"s_fq21jd":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};Aether.write("SimulatorWorkspace_0__activePlatform", "mweb");
try {
  Aether.helpers.applyViewportScaling("mweb");
} catch (e) {}},
"s_fyu7UL":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};Aether.write("SimulatorWorkspace_0__activePlatform", "android");
try {
  Aether.helpers.applyViewportScaling("android");
} catch (e) {}},
"s_mGbdNW":function(__ae_state,__ae_props,Aether,__ae_event){Aether.helpers.loadBrowseDirectory("")},
"s_nnOrX8":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};Aether.write("isLeftCollapsed", false);
try {
  setTimeout(() => Aether.helpers.applyViewportScaling(), 50);
} catch (e) {}},
"s_xCzguW":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const nextVal = Boolean(event.target.checked);
Aether.write("showErrors", nextVal);
Aether.helpers.applyCompilerDiagnosticFilter(Aether.read("allCompilerDiagnostics"), Aether.read("showFatal"), nextVal, Aether.read("showWarnings"), Aether.read("showSuggestions"))}},
"s_xccgGU":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;{const checked = Boolean(event.target.checked);
Aether.write("storage.forceRecompile", checked);
if (checked) {
  Aether.write("cacheEpoch", (Aether.read("cacheEpoch") || 0) + 1);
  Aether.helpers.fetchCompilerDiagnostics(Aether.read("sourcePath"), Aether.read("storage.compilerProfile") || "parity", true);
}}},
"s_ynfXIh":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};Aether.write("isRightCollapsed", false);
try {
  setTimeout(() => Aether.helpers.applyViewportScaling(), 50);
} catch (e) {}},
"s_z5CTO3":function(__ae_state,__ae_props,Aether,__ae_event){var e = __ae_event ?? {};var sys = Aether && Aether.sys;{Aether.helpers.initStudioViewportScaler();
Aether.helpers.syncBufferedLogs();
Aether.helpers.initServerStatusMonitor();
let initialDiagPath = undefined;
try {
  const win = Aether.helpers.getGlobalWin();
  const search = win?.location?.search || "";
  const params = new URLSearchParams(search);
  const fileParam = params.get("file");
  if (fileParam) {
    const resolved = Aether.helpers.resolveStudioFileUrl(fileParam);
    Aether.write("sourcePath", resolved.appRel);
    if (win && win["__aeAppBasePath"] !== undefined) {
      Aether.write("viewportSrc", resolved.vpUrl);
    }
    initialDiagPath = resolved.appRel;
  } else {
    Aether.helpers.syncBrowserUrlForFile("/index.tsx", true);
  }
  if (win && !win["__aeStudioPopstateBound"]) {
    win["__aeStudioPopstateBound"] = true;
    win.addEventListener("popstate", () => {
      try {
        const p = new URLSearchParams(win.location?.search || "");
        const f = p.get("file") || "index.tsx";
        const resolvedF = Aether.helpers.resolveStudioFileUrl(f);
        Aether.write("sourcePath", resolvedF.appRel);
        Aether.write("viewportSrc", resolvedF.vpUrl);
        Aether.helpers.fetchCompilerDiagnostics(resolvedF.appRel);
      } catch (err) {}
    });
  }
} catch (e) {}
Aether.helpers.ensureSourceRoot().then(() => {
  try {
    const win = Aether.helpers.getGlobalWin();
    const bp = win && win["__aeAppBasePath"] !== undefined ? String(win["__aeAppBasePath"] || "") : "/_aether";
    const params = new URLSearchParams(win?.location?.search || "");
    const fileParam = params.get("file");
    const targetFile = fileParam || win && win["__aeAppDefaultPath"] || "/index.tsx";
    const resolved = Aether.helpers.resolveStudioFileUrl(targetFile, bp);
    Aether.write("sourcePath", resolved.appRel);
    Aether.write("viewportSrc", resolved.vpUrl);
    Aether.helpers.fetchCompilerDiagnostics(resolved.appRel);
  } catch (e) {
    Aether.helpers.fetchCompilerDiagnostics(initialDiagPath);
  }
});
try {
  const effStudio = Aether.read("storage.studioTheme") === "light" ? "light" : "dark";
  if (Aether.read("storage.studioTheme") !== effStudio) {
    Aether.write("storage.studioTheme", effStudio);
  }
  Aether.write("sys.theme", effStudio);
  const effViewport = Aether.read("storage.viewportTheme") === "light" || Aether.read("storage.viewportTheme") === "dark" || Aether.read("storage.viewportTheme") === "system" ? Aether.read("storage.viewportTheme") : "system";
  if (Aether.read("storage.viewportTheme") !== effViewport) {
    Aether.write("storage.viewportTheme", effViewport);
  }
  const win = Aether.helpers.getGlobalWin();
  const mql = win?.matchMedia ? win.matchMedia("(prefers-color-scheme: dark)") : null;
  if (mql) {
    Aether.write("systemColorScheme", mql.matches ? "dark" : "light");
    if (!win["__aeStudioMqlBound"] && typeof mql.addEventListener === "function") {
      win["__aeStudioMqlBound"] = true;
      mql.addEventListener("change", (ev) => {
        Aether.write("systemColorScheme", ev?.matches ? "dark" : "light");
      });
    }
  }
} catch (e) {}}}
});
(function(){const g=typeof globalThis!==`undefined`?globalThis:typeof window!==`undefined`?window:this;const __ae_g=g;g.Aether=g.Aether||{};g.Aether.helpers=g.Aether.helpers||{};const Aether=g.Aether;{function formatNowTime(){try{const d=new Date;return d.toTimeString().slice(0,8)}catch(e){return`00:00:00`}}function relSrcWithExt(rel){if(/\.(a2ui\.jsonl|a2ui\.json|a2ui|tsx|ts|jsx|js|kt|kts|swift|dart|md|html|json)$/.test(rel)){return rel}if(rel.startsWith(`compose/`))return rel+`.kt`;if(rel.startsWith(`swiftui/`))return rel+`.swift`;if(rel.startsWith(`flutter/`))return rel+`.dart`;if(rel.startsWith(`docs/`))return rel+`.md`;return rel+`.tsx`}function formatCleanSrcArg(sourcePath,sourceRoot,ensureExt){const rel=String(sourcePath||`/index.tsx`).trim().replace(/^\/+/,``);const relWithExt=ensureExt?relSrcWithExt(rel):rel;const relSrc=rel?rel.startsWith(`src/`)?rel:`src/`+relWithExt:`src/index.tsx`;const rootClean=String(sourceRoot||``).trim().replace(/\/+$/,``);const relForRoot=rootClean.endsWith(`/src`)?relSrc.replace(/^src\//,``):relSrc;return rootClean?rootClean+`/`+relForRoot:relSrc}function formatCompilerReproCmd(sourcePath,sourceRoot,compilerProfile){const activeProf=compilerProfile||`parity`;const fullSrcArg=formatCleanSrcArg(sourcePath,sourceRoot,true);return`bin/aether build --src `+fullSrcArg+` --profile=`+activeProf}function normalizeAndSortDiagnostics(diagsList){const list=Array.isArray(diagsList)?diagsList:[];const sevRank=sev=>{const s=String(sev||``).toLowerCase();if(s===`fatal`)return 0;if(s===`error`)return 1;if(s===`warning`||s===`warn`)return 2;if(s===`suggestion`||s===`suggest`||s===`info`||s===`hint`){return 3}return 4};const normalized=list.map((d,idx)=>{const rawSev=String(d?.severity||`error`).toLowerCase();const sevKey=rawSev===`fatal`?`fatal`:rawSev===`warning`||rawSev===`warn`?`warning`:rawSev===`suggestion`||rawSev===`suggest`?`suggestion`:`error`;const tokName=sevKey===`fatal`?`fatal`:sevKey===`warning`?`warning`:sevKey===`suggestion`?`info`:`error`;const lineNum=Number(d?.span?.line||d?.line||d?.span?.start?.line||1);const colNum=Number(d?.span?.column||d?.column||d?.span?.start?.column||1);const codeframeText=String(d?.codeframe||d?.span?.snippet||d?.snippet||``).trim();const rawSug=String(d?.suggestion||d?.suggested_fix||``).trim();const suggestionText=rawSug?`💡 `+rawSug:``;const compTag=d?.component_name?`<`+String(d.component_name)+`>`:``;const nodeTag=d?.node_id?`#`+String(d.node_id):``;const diagId=d?.diagId||String(d?.code||`diag`)+`_`+String(lineNum)+`_`+String(colNum)+`_`+String(idx);return{...d,diagId,isCopied:Boolean(d?.isCopied),sevKey,cardBg:`var(--color-`+tokName+`-subtle)`,cardBorder:`1px solid var(--color-`+tokName+`)`,badgeBg:`var(--color-`+tokName+`)`,badgeFg:`var(--color-on-`+tokName+`)`,lineNum,colNum,locText:`line `+String(lineNum)+`:`+String(colNum),compTag,nodeTag,codeframeText,suggestionText}});return normalized.sort((a,b)=>{const rankDiff=sevRank(a.sevKey)-sevRank(b.sevKey);if(rankDiff!==0)return rankDiff;if(a.lineNum!==b.lineNum)return a.lineNum-b.lineNum;return a.colNum-b.colNum})}function computeCompilerTabStatus(sorted){const list=Array.isArray(sorted)?sorted:[];const totalCount=list.length;const hasErr=list.some(d=>d.sevKey===`fatal`||d.sevKey===`error`);const hasWarn=list.some(d=>d.sevKey===`warning`);if(totalCount>0){if(hasErr){return{label:`Compiler (`+String(totalCount)+` ❌)`,color:`var(--color-error)`}}if(hasWarn){return{label:`Compiler (`+String(totalCount)+` ⚠️)`,color:`var(--color-warning)`}}return{label:`Compiler (`+String(totalCount)+`)`,color:``}}return{label:`Compiler`,color:``}}function filterDiagnosticsBySeverity(sorted,fatal,errors,warnings,suggestions){const list=Array.isArray(sorted)?sorted:[];return list.filter(d=>{const sev=String(d?.sevKey||d?.severity||`error`).toLowerCase();if(sev===`fatal`)return fatal;if(sev===`error`)return errors;if(sev===`warning`)return warnings;if(sev===`suggestion`)return suggestions;return true})}function formatAllDiagnosticsAiPrompt(sourcePath,sourceRoot,compilerProfile,filteredDiagnostics,showFatal,showErrors,showWarnings,showSuggestions){const srcArg=formatCleanSrcArg(sourcePath,sourceRoot,false);const profile=compilerProfile||`parity`;const filtered=Array.isArray(filteredDiagnostics)?filteredDiagnostics:[];const labels=[];if(showFatal)labels.push(`Fatal`);if(showErrors)labels.push(`Error`);if(showWarnings)labels.push(`Warning`);if(showSuggestions)labels.push(`Suggestion`);const scopeDesc=labels.length===0?`no findings (all filters unchecked)`:labels.length===1?labels[0]:labels.length===2?labels[0]+` and `+labels[1]:labels.slice(0,-1).join(`, `)+`, and `+labels[labels.length-1];if(filtered.length===0){return`No compiler findings match the active severity filters (`+(labels.join(`, `)||`none`)+") for `"+srcArg+`\`.

All `+(labels.join(`, `)||`selected`)+" checks passed cleanly on profile `"+profile+`\`.

Verification command:
\`\`\`bash
bin/aether build --src `+srcArg+` --profile=`+profile+"\n```"}const findingsLines=filtered.map((d,idx)=>{const sevKey=String(d?.sevKey||d?.severity||`error`).toUpperCase();const code=d?.code?" `"+String(d.code)+"`":``;const ln=d?.lineNum||d?.span?.line||1;const cn=d?.colNum||d?.span?.column||1;const msg=String(d?.message||``);const rawSug=String(d?.suggestion||d?.suggested_fix||``).trim();const suggestion=rawSug?`
   - Suggestion: `+rawSug:``;const compInfo=d?.component_name?` <`+String(d.component_name)+`>`:``;const nodeInfo=d?.node_id?` (#`+String(d.node_id)+`)`:``;const targetTag=compInfo||nodeInfo?` on`+compInfo+nodeInfo:``;const cfText=String(d?.codeframeText||d?.codeframe||``).trim();const cfBlock=cfText?"\n   ```\n   "+cfText.split(`
`).join(`
   `)+"\n   ```":``;return String(idx+1)+`. **[`+sevKey+`]**`+code+targetTag+` at line `+String(ln)+`:`+String(cn)+`
   - Message: `+msg+suggestion+cfBlock});return`Please resolve the **`+scopeDesc+"** compiler findings for `"+srcArg+`\`.

### Context
- **Target File**: \``+srcArg+"`\n- **Compiler Profile**: `"+profile+`\`
- **Active Filter Scope**: `+labels.join(`, `)+`
- **Matching Findings**: `+String(filtered.length)+` total

### Verification Command
Run this command in the terminal to reproduce the findings or verify your fixes:
\`\`\`bash
bin/aether build --src `+srcArg+` --profile=`+profile+`
\`\`\`

### Prioritized Findings (`+scopeDesc+`)
`+findingsLines.join(`

`)+`

### Instructions
1. Inspect \``+srcArg+`\` at the flagged locations.
2. Resolve all **`+scopeDesc+`** findings according to Aether cross-platform design guidelines.
3. Re-run the verification command in the terminal to ensure clean compilation.`}function formatSingleDiagnosticAiPrompt(d,sourcePath,sourceRoot,compilerProfile){const srcArg=formatCleanSrcArg(sourcePath,sourceRoot,false);const profile=compilerProfile||`parity`;const sevKey=String(d?.sevKey||d?.severity||`error`).toUpperCase();const code=d?.code?" `"+String(d.code)+"`":``;const ln=d?.lineNum||d?.span?.line||d?.line||1;const cn=d?.colNum||d?.span?.column||d?.column||1;const msg=String(d?.message||``);const rawSug=String(d?.suggestion||d?.suggested_fix||``).trim();const sugLine=rawSug?`- **Suggestion**: `+rawSug+`
`:``;const compPart=d?.component_name?"`<"+String(d.component_name)+">`":``;const nodePart=d?.node_id?"(`#"+String(d.node_id)+"`)":``;const targetLine=compPart||nodePart?`- **Component**: `+[compPart,nodePart].filter(Boolean).join(` `)+`
`:``;const cfText=String(d?.codeframeText||d?.codeframe||``).trim();const cfBlock=cfText?"\n```\n"+cfText+"\n```\n":``;return"Please fix the following Aether compiler finding in `"+srcArg+`\`:

- **Finding**: [`+sevKey+`]`+code+`
- **Location**: line `+String(ln)+`, column `+String(cn)+`
`+targetLine+"- **Profile**: `"+profile+`\`
- **Message**: `+msg+`
`+sugLine+cfBlock+`
To verify your fix in the terminal, run:
\`\`\`bash
bin/aether build --src `+srcArg+` --profile=`+profile+`
\`\`\`

Please edit the source file to resolve this finding and verify that the build succeeds with zero errors.`}function filterConsoleLogsByLevel(logsList,levelFilter){const list=Array.isArray(logsList)?logsList:[];return list.filter(l=>{const lvl=String(l?.level||`INFO`).toUpperCase();if(levelFilter===`error`)return lvl===`ERROR`||lvl===`FATAL`;if(levelFilter===`warn`){return lvl===`WARN`||lvl===`WARNING`||lvl===`ERROR`||lvl===`FATAL`}if(levelFilter===`info`)return lvl!==`DEBUG`;return true})}function mapBufferedServerLogs(rawLogs){const list=Array.isArray(rawLogs)?rawLogs:[];return list.map((l,idx)=>({id:`srv_`+String(idx)+`_`+String(Date.now()),time:formatNowTime(),level:String(l?.level||`INFO`).toUpperCase(),tag:l?.tag||l?.source||`SRV`,message:String(l?.message||``),file:l?.location?.file||l?.file||``,lineno:l?.location?.line||l?.lineno||0,stack:l?.stack||``}))}function enrichBrowseItems(rawItems){const supportedExts=[`.kt`,`.kts`,`.swift`,`.tsx`,`.ts`,`.jsx`,`.js`,`.dart`,`.md`,`.html`,`.a2ui`];return(rawItems||[]).map(item=>{const lowerName=String(item.name||``).toLowerCase();const dotIdx=item.name?item.name.lastIndexOf(`.`):-1;const ext=dotIdx>=0?item.name.slice(dotIdx).toLowerCase():``;const isA2uiJson=lowerName.endsWith(`.a2ui.json`)||lowerName.endsWith(`.a2ui.jsonl`);const isSupported=item.is_dir||supportedExts.includes(ext)||isA2uiJson;return{name:item.name,is_dir:Boolean(item.is_dir),path:item.path,isSupported}})}function resolveStudioFileUrl(fileParam,basePath){const clean=String(fileParam||`index.tsx`).replace(/^\/+/,``);const bp=basePath!==undefined?String(basePath||``).replace(/\/+$/,``):typeof globalThis!==`undefined`&&globalThis[`__aeAppBasePath`]!==undefined?String(globalThis[`__aeAppBasePath`]||``).replace(/\/+$/,``):`/_aether`;const bpNoSlash=bp.replace(/^\/+/,``);const appRel=bpNoSlash&&clean.startsWith(bpNoSlash+`/`)?`/`+clean.slice(bpNoSlash.length+1):bpNoSlash&&clean===bpNoSlash?`/index.tsx`:clean.startsWith(`_aether/`)?`/`+clean.slice(`_aether/`.length):clean===`_aether`?`/index.tsx`:`/`+clean;const vpUrl=bp?appRel===`/`?bp+`/index.tsx`:bp+appRel:appRel;return{appRel,vpUrl}}function getGlobalDoc(){try{const g=typeof globalThis!==`undefined`?globalThis:null;return g?g[`document`]:null}catch(e){return null}}function getGlobalWin(){try{const g=typeof globalThis!==`undefined`?globalThis:null;return g?g[`window`]:null}catch(e){return null}}function applyViewportScaling(platformOverride,autoFitOverride,scaleOverride){try{const win=getGlobalWin();const doc=getGlobalDoc();if(!doc)return;const container=doc.getElementById(`simulator_frames_container`);const frame=doc.getElementById(`frame_simulator`);const wrapper=doc.getElementById(`simulator_viewport_wrapper`);const chkAuto=doc.getElementById(`chk_auto_fit`);const selectScale=doc.getElementById(`select_viewport_scale`);if(!container||!frame||!wrapper)return;if(win&&!container[`__ro_attached`]){const RO=win[`ResizeObserver`];if(typeof RO!==`undefined`){const ro=new RO(function(){applyViewportScaling()});ro.observe(container);container[`__ro_attached`]=true}}if(container.clientWidth<50||container.clientHeight<50)return;const isAuto=autoFitOverride!==undefined?autoFitOverride:chkAuto?chkAuto.checked:true;if(chkAuto&&autoFitOverride!==undefined){chkAuto.checked=isAuto}const platform=platformOverride||frame.getAttribute(`data-platform`)||`android`;let targetWidth=412;let targetHeight=915;let chromeHeaderHeight=26;if(platform===`ios`){targetWidth=393;targetHeight=852;chromeHeaderHeight=28}else if(platform===`mweb`){targetWidth=390;targetHeight=844;chromeHeaderHeight=61}else if(platform===`dweb`){targetWidth=1280;targetHeight=800;chromeHeaderHeight=35}const totalTargetHeight=targetHeight+chromeHeaderHeight;const padX=12;const padY=12;const availableWidth=Math.max(10,container.clientWidth-padX);const availableHeight=Math.max(10,container.clientHeight-padY);let scaleRatio=1;if(isAuto){if(selectScale){selectScale.disabled=true}const scaleWidth=availableWidth/targetWidth;const scaleHeight=availableHeight/totalTargetHeight;scaleRatio=Math.min(scaleWidth,scaleHeight);container.style.justifyContent=`center`;container.style.alignItems=`center`;container.style.overflow=`hidden`;wrapper.style.overflow=`hidden`;wrapper.setAttribute(`data-autofit`,`true`)}else{if(selectScale){selectScale.disabled=false;if(scaleOverride!==undefined){selectScale.value=scaleOverride}}let scaleVal=scaleOverride||(selectScale?selectScale.value:`1.0`);if(scaleVal===`auto`||!parseFloat(scaleVal)){scaleVal=`1.0`}scaleRatio=parseFloat(scaleVal)||1;container.style.justifyContent=`flex-start`;container.style.alignItems=targetWidth*scaleRatio>container.clientWidth?`flex-start`:`center`;container.style.overflow=`auto`;wrapper.style.overflow=`visible`;wrapper.setAttribute(`data-autofit`,`false`)}frame.classList.remove(`platform-android`,`platform-ios`,`platform-mweb`,`platform-dweb`);frame.classList.add(`platform-`+platform);frame.setAttribute(`data-platform`,platform);frame.style.width=targetWidth+`px`;frame.style.height=totalTargetHeight+`px`;frame.style.transform=`scale(`+scaleRatio+`)`;frame.style.transformOrigin=`top center`;frame.style.flexShrink=`0`;wrapper.style.width=Math.round(targetWidth*scaleRatio)+`px`;wrapper.style.height=Math.round(totalTargetHeight*scaleRatio)+`px`;frame.style.visibility=`visible`}catch(err){}}function initStudioViewportScaler(){try{const win=getGlobalWin();if(!win)return;win[`__applyStudioViewportScaling`]=applyViewportScaling;applyViewportScaling();if(typeof win[`requestAnimationFrame`]===`function`){win[`requestAnimationFrame`](function(){applyViewportScaling()})}if(typeof win[`setTimeout`]===`function`){win[`setTimeout`](function(){applyViewportScaling()},50);win[`setTimeout`](function(){applyViewportScaling()},150)}if(win[`__studioScalerInitialized`]){return}win[`__studioScalerInitialized`]=true;win.addEventListener(`resize`,function(){applyViewportScaling()});const doc=getGlobalDoc();const container=doc?doc.getElementById(`simulator_frames_container`):null;const RO=win[`ResizeObserver`];if(container&&typeof RO!==`undefined`){const ro=new RO(function(){applyViewportScaling()});ro.observe(container);container[`__ro_attached`]=true}const iframe=doc?doc.getElementById(`simulator_viewport_iframe`):null;if(iframe&&!iframe[`__load_attached`]){iframe.addEventListener(`load`,function(){applyViewportScaling()});iframe[`__load_attached`]=true}}catch(e){}}function syncBrowserUrlForFile(filePath,replaceOnly){try{const win=getGlobalWin();if(!win||!win.history||!win.location)return;let clean=String(filePath||``).trim().replace(/^\/+/,``);if(clean===`_aether`||clean===`_aether/`){clean=`index.tsx`}else if(clean.startsWith(`_aether/`)){clean=clean.slice(`_aether/`.length)}if(!clean)clean=`index.tsx`;const search=win.location.search||``;const params=new URLSearchParams(search);const currentFile=params.get(`file`);if(currentFile===clean)return;params.set(`file`,clean);const queryStr=params.toString();const nextHref=(win.location.pathname||`/_aether/studio`)+(queryStr?`?`+queryStr:``)+(win.location.hash||``);const isUpgradeOnly=Boolean(currentFile)&&String(currentFile).replace(/\.(tsx|ts|jsx|js|kt|kts|md|markdown|html)$/,``).replace(/(^|\/)index$/,``)===clean.replace(/\.(tsx|ts|jsx|js|kt|kts|md|markdown|html)$/,``).replace(/(^|\/)index$/,``);if(replaceOnly||isUpgradeOnly||!currentFile){win.history.replaceState({file:clean},``,nextHref)}else{win.history.pushState({file:clean},``,nextHref)}}catch(e){}}const applyConsoleLogFilter=(logsList,levelFilter)=>{Aether.write(`consoleLogs`,filterConsoleLogsByLevel(logsList,levelFilter))};const applyCompilerDiagnosticFilter=(diagsList,fatal,errors,warnings,suggestions,profOverride,pathOverride,rootOverride)=>{const sorted=normalizeAndSortDiagnostics(diagsList);const status=computeCompilerTabStatus(sorted);Aether.write(`compilerTabLabel`,status.label);Aether.write(`compilerTabColor`,status.color);Aether.write(`compilerReproCmd`,formatCompilerReproCmd(pathOverride||Aether.read(`sourcePath`)||`/index.tsx`,rootOverride||Aether.read(`sourceRoot`)||``,profOverride||Aether.read(`storage.compilerProfile`)||`parity`));Aether.write(`compilerDiagnostics`,filterDiagnosticsBySeverity(sorted,fatal,errors,warnings,suggestions))};const appendConsoleLog=(level,tag,message,file,lineno,stack)=>{const entry={id:String(Date.now())+`_`+String(Math.random()),time:formatNowTime(),level:String(level||`INFO`).toUpperCase(),tag:tag||`APP`,message:String(message||``),file:file||``,lineno:lineno||0,stack:stack||``};const next=[...Aether.read(`allConsoleLogs`)||[],entry].slice(-150);Aether.write(`allConsoleLogs`,next);applyConsoleLogFilter(next,Aether.read(`logLevelFilter`))};const syncBufferedLogs=async()=>{try{const res=await fetch(`/_aether/api/dev/logs?limit=100`);if(!res.ok)return;const data=await res.json();const rawLogs=Array.isArray(data?.logs)?data.logs:[];if(rawLogs.length>0){const mapped=mapBufferedServerLogs(rawLogs);Aether.write(`allConsoleLogs`,mapped);applyConsoleLogFilter(mapped,Aether.read(`logLevelFilter`))}}catch(e){}};const clearConsoleLogs=async()=>{Aether.write(`allConsoleLogs`,[]);Aether.write(`consoleLogs`,[]);try{await fetch(`/_aether/api/dev/logs/clear`,{method:`POST`})}catch(e){}};const ensureSourceRoot=async()=>{const __ae_snap_sourceRoot=Aether.read(`sourceRoot`);const win=getGlobalWin();if(__ae_snap_sourceRoot&&win&&win[`__aeAppBasePath`]!==undefined){return __ae_snap_sourceRoot}try{const res=await fetch(`/_aether/api/dev/workspace/metadata`);if(res.ok){const meta=await res.json();if(win&&meta.base_path!==undefined){win[`__aeAppBasePath`]=String(meta.base_path||``)}if(win&&meta.default_path){win[`__aeAppDefaultPath`]=String(meta.default_path)}const root=meta.source_root||meta.workspace_root||``;if(root){Aether.write(`sourceRoot`,root);return root}}}catch(e){}return __ae_snap_sourceRoot||``};const fetchCompilerDiagnostics=async(targetPath,profileOverride,forceOverride)=>{const win=getGlobalWin();const reqId=win?win[`__aeDiagReqSeq`]=(Number(win[`__aeDiagReqSeq`])||0)+1:1;const rawTarget=targetPath||Aether.read(`sourcePath`)||`/index.tsx`;const cleanPath=rawTarget.split(/[?#]/)[0];const activeProf=profileOverride||Aether.read(`storage.compilerProfile`)||`parity`;const isForce=forceOverride!==undefined?forceOverride:Aether.read(`storage.forceRecompile`);const root=await ensureSourceRoot();if(win&&win[`__aeDiagReqSeq`]!==reqId)return;try{const url=`/_aether/api/dev/workspace/diagnostics?path=`+encodeURIComponent(cleanPath)+`&profile=`+encodeURIComponent(activeProf)+(isForce?`&force=1`:``)+`&_t=`+String(Date.now());const res=await fetch(url);if(win&&win[`__aeDiagReqSeq`]!==reqId)return;if(res.ok){const data=await res.json();if(win&&win[`__aeDiagReqSeq`]!==reqId)return;const diags=Array.isArray(data?.diagnostics)?data.diagnostics:Array.isArray(data)?data:[];const normalized=normalizeAndSortDiagnostics(diags);Aether.write(`allCompilerDiagnostics`,normalized);applyCompilerDiagnosticFilter(normalized,Aether.read(`showFatal`),Aether.read(`showErrors`),Aether.read(`showWarnings`),Aether.read(`showSuggestions`),activeProf,cleanPath,root)}}catch(e){}};const loadBrowseDirectory=async dirPath=>{Aether.write(`showBrowseModal`,true);Aether.write(`browsePath`,dirPath);Aether.write(`browseLoading`,true);Aether.write(`browseError`,``);try{const res=await fetch(`/_aether/api/dev/workspace/files?mode=browse_dir&path=${encodeURIComponent(dirPath)}`);if(!res.ok){const err=await res.json();Aether.write(`browseError`,err?.error||`Failed to list directory.`);Aether.write(`browseItems`,[])}else{const rawItems=await res.json();Aether.write(`browseItems`,enrichBrowseItems(rawItems))}}catch(e){Aether.write(`browseError`,e?.message||`Failed to list directory.`);Aether.write(`browseItems`,[])}Aether.write(`browseLoading`,false)};const initServerStatusMonitor=()=>{try{if(typeof Aether?.subscribe===`function`){Aether.subscribe(`development`,{onConnected:()=>{Aether.write(`serverStatus`,`active`)},onConnecting:()=>{Aether.write(`serverStatus`,`connecting`)},onError:()=>{Aether.write(`serverStatus`,`offline`)},onLayoutResponse:()=>{Aether.write(`cacheEpoch`,prev=>prev+1);fetchCompilerDiagnostics(undefined,undefined,true)}})}}catch(e){}};try{Object.assign(__ae_g.Aether.helpers,{formatCleanSrcArg,formatNowTime,getGlobalWin,initStudioViewportScaler,applyViewportScaling,resolveStudioFileUrl,syncBrowserUrlForFile,applyCompilerDiagnosticFilter,appendConsoleLog,syncBufferedLogs,ensureSourceRoot,fetchCompilerDiagnostics,loadBrowseDirectory,initServerStatusMonitor,formatAllDiagnosticsAiPrompt,formatSingleDiagnosticAiPrompt})}catch(e){}};})();
