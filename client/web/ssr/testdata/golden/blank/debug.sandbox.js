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

globalThis.__ae_sandbox_register({
  handlers: {
    "s_YRPbRn": async function(__ae_state, __ae_props, Aether, __ae_event) {
    var event = __ae_event;
      Aether.helpers.handleCheckEmbedded(event);
    },
    "s_bS5zAq": async function(__ae_state, __ae_props, Aether, __ae_event) {
    var event = __ae_event;
      Aether.helpers.handleFocusCompiler(event);
    },
    "s_i3tYM4": async function(__ae_state, __ae_props, Aether, __ae_event) {
    var event = __ae_event;
      Aether.helpers.handleFocusDiagnostic(event);
    }
  },
  module: async function(__ae_state, __ae_props, Aether, __ae_event) {
(function(){const g=typeof globalThis!==`undefined`?globalThis:typeof window!==`undefined`?window:this;const __ae_g=g;g.Aether=g.Aether||{};g.Aether.helpers=g.Aether.helpers||{};const Aether=g.Aether;{const handleCheckEmbedded=()=>{const g=typeof globalThis!==`undefined`?globalThis:null;const p=g?g.parent:null;if(p&&p!==g){Aether.write(`isEmbedded`,true)}};const handleCopy=()=>{Aether.clipboard?.writeText(Aether.read(`reproCommand`));Aether.haptics?.(`success`);Aether.write(`copied`,true);setTimeout(()=>Aether.write(`copied`,false),2e3)};const handleCopyAiPrompt=()=>{Aether.clipboard?.writeText(Aether.read(`aiPrompt`));Aether.haptics?.(`success`);Aether.write(`aiCopied`,true);setTimeout(()=>Aether.write(`aiCopied`,false),2e3)};const handleFocusDiagnostic=e=>{if(e&&typeof e.preventDefault===`function`){e.preventDefault()}const g=typeof globalThis!==`undefined`?globalThis:null;const p=g?g.parent:null;if(p&&p!==g){try{if(typeof p.setLeftCollapsed===`function`){p.setLeftCollapsed(false)}}catch(err){}try{const ed=p.CodeEditor||p.editor||p.monaco;if(ed&&typeof ed.jumpToLine===`function`){if(typeof ed.refresh===`function`){ed.refresh()}ed.jumpToLine(Aether.read(`errorLine`),Aether.read(`errorCol`))}}catch(err){}try{p.postMessage({type:`AETHER_FOCUS_DIAGNOSTIC`,file:Aether.read(`filePath`),line:Aether.read(`errorLine`),col:Aether.read(`errorCol`)},`*`)}catch(err){}}else{try{if(typeof Aether?.navigate===`function`){Aether.navigate(Aether.read(`studioUrl`))}else if(g&&typeof g.open===`function`){g.open(Aether.read(`studioUrl`),`_blank`,`noopener,noreferrer`)}}catch(err){}}};const handleFocusCompiler=e=>{if(e&&typeof e.preventDefault===`function`){e.preventDefault()}const g=typeof globalThis!==`undefined`?globalThis:null;const p=g?g.parent:null;if(p&&p!==g){p.postMessage({type:`AETHER_FOCUS_TAB`,tab:`compiler`},`*`)}};try{Object.assign(__ae_g.Aether.helpers,{handleCheckEmbedded,handleCopy,handleCopyAiPrompt,handleFocusDiagnostic,handleFocusCompiler})}catch(e){}};})();
  }
});
