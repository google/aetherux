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

export const metadata = {
  title: 'Compilation Error',
  description:
    'Aether development compiler error diagnostics and actionable next steps.',
};

/**
 * Lean terminal-styled debug error screen with actionable next steps,
 * deep link to Studio Compiler tab, and 1-click CLI reproduction command.
 */
export default function DebugScreen(props: any) {
  const [copied, setCopied] = useState(false);
  const [aiCopied, setAiCopied] = useState(false);

  // State hydrated by server DiagnosticSink
  const [isEmbedded, setIsEmbedded] = useState(false);
  const [filePath] = useState('unknown_source');
  const [errorLine] = useState(1);
  const [errorCol] = useState(1);
  const [route] = useState('/');
  const [profile] = useState('parity');
  const [compilerTitle] = useState('JSX Compilation Failure');
  const [reproCommand] = useState('bin/aether build');
  const [errorCode] = useState('AE1000');
  const [errorTitle] = useState('Compiler Error');
  const [errorMessage] = useState('Compilation failed');
  const [errorCodeframe] = useState('');
  const [errorFix] = useState('');
  const [hasFix] = useState(false);
  const [primaryDiagnostic] = useState<any>(null);
  const [diagnostics] = useState<any[]>([]);
  const [studioUrl] = useState('/_aether/studio');
  const [aiPrompt] = useState('');

  const handleCheckEmbedded = () => {
    const g: any = typeof globalThis !== 'undefined' ? globalThis : null;
    const p = g ? g.parent : null;
    if (p && p !== g) {
      setIsEmbedded(true);
    }
  };

  const handleCopy = () => {
    Aether.clipboard?.writeText(reproCommand);
    Aether.haptics?.('success');
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  const handleCopyAiPrompt = () => {
    Aether.clipboard?.writeText(aiPrompt);
    Aether.haptics?.('success');
    setAiCopied(true);
    setTimeout(() => setAiCopied(false), 2000);
  };

  const handleFocusDiagnostic = (e?: any) => {
    if (e && typeof e.preventDefault === 'function') {
      e.preventDefault();
    }
    const g: any = typeof globalThis !== 'undefined' ? globalThis : null;
    const p = g ? g.parent : null;
    if (p && p !== g) {
      try {
        if (typeof p.setLeftCollapsed === 'function') {
          p.setLeftCollapsed(false);
        }
      } catch (err) {}
      try {
        const ed = p.CodeEditor || p.editor || p.monaco;
        if (ed && typeof ed.jumpToLine === 'function') {
          if (typeof ed.refresh === 'function') {
            ed.refresh();
          }
          ed.jumpToLine(errorLine, errorCol);
        }
      } catch (err) {}
      try {
        p.postMessage(
          {
            type: 'AETHER_FOCUS_DIAGNOSTIC',
            file: filePath,
            line: errorLine,
            col: errorCol,
          },
          '*',
        );
      } catch (err) {}
    } else {
      try {
        if (typeof Aether?.navigate === 'function') {
          Aether.navigate(studioUrl);
        } else if (g && typeof g.open === 'function') {
          g.open(studioUrl, '_blank', 'noopener,noreferrer');
        }
      } catch (err) {}
    }
  };

  const handleFocusCompiler = (e?: any) => {
    if (e && typeof e.preventDefault === 'function') {
      e.preventDefault();
    }
    const g: any = typeof globalThis !== 'undefined' ? globalThis : null;
    const p = g ? g.parent : null;
    if (p && p !== g) {
      p.postMessage({type: 'AETHER_FOCUS_TAB', tab: 'compiler'}, '*');
    }
  };

  return (
    <VStack
      id="ae_debug_root"
      onAppear={handleCheckEmbedded}
      style={{
        padding: '24px 16px',
        minHeight: '100vh',
        boxSizing: 'border-box',
        backgroundColor: '#0d1117',
        color: '#c9d1d9',
        fontFamily: 'var(--font-sans)',
        fontSize: 13,
        lineHeight: '20px',
      }}>
      <VStack
        style={{
          maxWidth: 720,
          width: '100%',
          margin: '0 auto',
          border: '1px solid #30363d',
          borderRadius: 8,
          backgroundColor: '#161b22',
          overflow: 'hidden',
          flexShrink: 0,
        }}>
        <HStack
          style={{
            padding: '12px 16px',
            alignItems: 'center',
            justifyContent: 'space-between',
            width: '100%',
            boxSizing: 'border-box',
            flexWrap: 'wrap',
            gap: 8,
          }}>
          <HStack style={{alignItems: 'center', gap: 8}}>
            <span
              style={{
                backgroundColor: '#3c181a',
                color: '#ff7b72',
                border: '1px solid #f85149',
                borderRadius: 4,
                padding: '2px 8px',
                fontWeight: 700,
                fontSize: 11,
                lineHeight: '16px',
              }}>
              HTTP 500
            </span>
            <span
              style={{
                color: '#f0f6fc',
                fontWeight: 600,
                fontSize: 16,
                lineHeight: '22px',
              }}>
              {compilerTitle}
            </span>
          </HStack>
          <HStack style={{alignItems: 'center', gap: 6}}>
            <span style={{color: '#8b949e', fontSize: 11, lineHeight: '16px'}}>
              Profile:
            </span>
            <span
              style={{
                backgroundColor: '#1c2d42',
                color: '#58a6ff',
                border: '1px solid #388bfd',
                borderRadius: 4,
                padding: '2px 8px',
                fontWeight: 600,
                fontSize: 11,
                lineHeight: '16px',
              }}>
              {profile}
            </span>
          </HStack>
        </HStack>
        <VStack
          style={{
            height: 1,
            width: '100%',
            backgroundColor: '#30363d',
            flexShrink: 0,
          }}
        />
        <VStack
          style={{
            padding: '10px 16px',
            backgroundColor: '#090d13',
            fontSize: 12,
            gap: 6,
            width: '100%',
            boxSizing: 'border-box',
          }}>
          <HStack style={{alignItems: 'center', gap: 8, flexWrap: 'wrap'}}>
            <span
              style={{
                color: '#8b949e',
                fontSize: 11,
                lineHeight: '18px',
                width: 48,
                flexShrink: 0,
              }}>
              Route
            </span>
            <code
              style={{
                color: '#79c0ff',
                backgroundColor: '#161b22',
                padding: '1px 6px',
                borderRadius: 4,
                fontSize: 11,
                lineHeight: '16px',
              }}>
              {route.startsWith('/') ? route : '/' + route}
            </code>
          </HStack>
          <HStack style={{alignItems: 'center', gap: 8, flexWrap: 'wrap'}}>
            <span
              style={{
                color: '#8b949e',
                fontSize: 11,
                lineHeight: '18px',
                width: 48,
                flexShrink: 0,
              }}>
              Source
            </span>
            <code
              style={{
                color: '#e6edf3',
                backgroundColor: '#161b22',
                padding: '1px 6px',
                borderRadius: 4,
                fontSize: 11,
                lineHeight: '16px',
                wordBreak: 'break-all',
              }}>
              {filePath}
            </code>
            <a
              onClick={handleFocusDiagnostic}
              title={`Jump to line ${errorLine}, col ${errorCol} in editor`}
              style={{
                color: '#38bdf8',
                textDecoration: 'underline',
                cursor: 'pointer',
                fontSize: 11,
                lineHeight: '16px',
              }}>
              line {errorLine}:{errorCol}
            </a>
          </HStack>
        </VStack>
        <VStack
          style={{
            height: 1,
            width: '100%',
            backgroundColor: '#30363d',
            flexShrink: 0,
          }}
        />
        <VStack
          style={{
            padding: 16,
            gap: 14,
            width: '100%',
            boxSizing: 'border-box',
          }}>
          <VStack style={{gap: 6}}>
            <HStack style={{gap: 8, alignItems: 'center', flexWrap: 'wrap'}}>
              <span
                style={{
                  backgroundColor: '#3c181a',
                  color: '#ff7b72',
                  border: '1px solid #f85149',
                  borderRadius: 4,
                  padding: '2px 8px',
                  fontWeight: 700,
                  fontSize: 11,
                  lineHeight: '16px',
                  flexShrink: 0,
                }}>
                {errorCode}
              </span>
              <span
                style={{
                  color: '#f0f6fc',
                  fontWeight: 600,
                  fontSize: 14,
                  lineHeight: '20px',
                }}>
                {errorTitle}
              </span>
            </HStack>
            <span style={{color: '#c9d1d9', fontSize: 12, lineHeight: '18px'}}>
              {errorMessage}
            </span>
          </VStack>
          <VStack
            style={{
              backgroundColor: '#090d13',
              border: '1px solid #30363d',
              borderRadius: 6,
              overflow: 'hidden',
            }}>
            <HStack
              style={{
                justifyContent: 'space-between',
                alignItems: 'center',
                padding: '6px 12px',
                borderBottom: '1px solid #30363d',
                backgroundColor: '#161b22',
              }}>
              <span
                style={{
                  color: '#8b949e',
                  fontSize: 11,
                  fontWeight: 600,
                  letterSpacing: '0.5px',
                }}>
                CODEFRAME
              </span>
              <button
                onClick={handleCopyAiPrompt}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 4,
                  backgroundColor: aiCopied ? '#238636' : '#21262d',
                  color: '#c9d1d9',
                  border: '1px solid #30363d',
                  borderRadius: 4,
                  padding: '3px 8px',
                  cursor: 'pointer',
                  fontSize: 11,
                  lineHeight: '14px',
                }}>
                <svg
                  width="12"
                  height="12"
                  viewBox="0 0 24 24"
                  fill="currentColor">
                  <path d="M12 0L14.59 9.41L24 12L14.59 14.59L12 24L9.41 14.59L0 12L9.41 9.41L12 0Z" />
                </svg>
                <span>{aiCopied ? 'Copied' : 'Copy'}</span>
              </button>
            </HStack>
            <pre
              style={{
                margin: 0,
                padding: 12,
                overflowX: 'auto',
                fontSize: 12,
                lineHeight: '18px',
                color: '#e6edf3',
                whiteSpace: 'pre',
                fontFamily: 'var(--font-mono)',
                backgroundColor: 'transparent',
              }}>
              {errorCodeframe}
            </pre>
          </VStack>
          <VStack
            visible={hasFix}
            style={{
              backgroundColor: '#261c0e',
              border: '1px solid #9e6a03',
              borderRadius: 6,
              padding: '10px 12px',
              gap: 4,
            }}>
            <span
              style={{
                color: '#f2cc60',
                fontWeight: 600,
                fontSize: 12,
                lineHeight: '16px',
              }}>
              💡 Suggested Fix
            </span>
            <span style={{color: '#d29922', fontSize: 12, lineHeight: '18px'}}>
              {errorFix}
            </span>
          </VStack>
          <VStack
            style={{
              height: 1,
              width: '100%',
              backgroundColor: '#30363d',
              margin: '4px 0',
            }}
          />
          <VStack style={{gap: 10}}>
            <span
              style={{
                fontWeight: 600,
                color: '#f0f6fc',
                fontSize: 12,
                lineHeight: '16px',
              }}>
              🛠️ Actionable Next Steps:
            </span>
            <VStack style={{gap: 8, paddingLeft: 4}}>
              <HStack style={{gap: 8, alignItems: 'flex-start'}}>
                <span
                  style={{
                    color: '#58a6ff',
                    fontSize: 12,
                    lineHeight: '18px',
                    fontWeight: 600,
                  }}>
                  1.
                </span>
                <span
                  style={{color: '#c9d1d9', fontSize: 12, lineHeight: '18px'}}>
                  Inspect all diagnostics and filter by severity in the{' '}
                  <strong
                    onClick={handleFocusCompiler}
                    style={{
                      color: '#f0f6fc',
                      cursor: isEmbedded ? 'pointer' : 'default',
                      textDecoration: isEmbedded ? 'underline' : 'none',
                    }}>
                    Compiler tab
                  </strong>{' '}
                  in Studio console panel 👉
                </span>
              </HStack>
              <HStack style={{gap: 8, alignItems: 'flex-start'}}>
                <span
                  style={{
                    color: '#58a6ff',
                    fontSize: 12,
                    lineHeight: '18px',
                    fontWeight: 600,
                  }}>
                  2.
                </span>
                <span
                  style={{color: '#c9d1d9', fontSize: 12, lineHeight: '18px'}}>
                  {isEmbedded ? 'Jump to ' : 'Open in '}
                  <a
                    onClick={handleFocusDiagnostic}
                    title={
                      isEmbedded
                        ? `Jump to line ${errorLine}, col ${errorCol} in editor`
                        : 'Open in Aether Studio'
                    }
                    style={{
                      color: '#58a6ff',
                      textDecoration: 'underline',
                      cursor: 'pointer',
                    }}>
                    {isEmbedded
                      ? `Error in Editor (line ${errorLine}:${errorCol})`
                      : 'Aether Studio'}
                  </a>
                </span>
              </HStack>
              <HStack style={{gap: 8, alignItems: 'flex-start'}}>
                <span
                  style={{
                    color: '#58a6ff',
                    fontSize: 12,
                    lineHeight: '18px',
                    fontWeight: 600,
                  }}>
                  3.
                </span>
                <span
                  style={{color: '#c9d1d9', fontSize: 12, lineHeight: '18px'}}>
                  Quick Bypass: Switch profile to{' '}
                  <code
                    style={{
                      color: '#79c0ff',
                      backgroundColor: '#090d13',
                      padding: '1px 5px',
                      borderRadius: 4,
                      fontSize: 11,
                    }}>
                    permissive
                  </code>{' '}
                  to drop non-portable code during prototyping.
                </span>
              </HStack>
            </VStack>
            <HStack
              style={{
                alignItems: 'center',
                gap: 8,
                backgroundColor: '#090d13',
                border: '1px solid #30363d',
                borderRadius: 6,
                padding: '8px 12px',
                boxSizing: 'border-box',
                width: '100%',
                marginTop: 4,
              }}>
              <span
                style={{
                  color: '#8b949e',
                  fontSize: 12,
                  lineHeight: '20px',
                  userSelect: 'none',
                }}>
                $
              </span>
              <code
                style={{
                  flex: 1,
                  minWidth: 0,
                  color: '#79c0ff',
                  fontSize: 12,
                  lineHeight: '20px',
                  whiteSpace: 'nowrap',
                  overflowX: 'auto',
                }}>
                {reproCommand}
              </code>
              <button
                onClick={handleCopy}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 4,
                  backgroundColor: copied ? '#238636' : '#21262d',
                  color: '#c9d1d9',
                  border: '1px solid #30363d',
                  borderRadius: 4,
                  padding: '4px 10px',
                  cursor: 'pointer',
                  fontSize: 12,
                  lineHeight: '16px',
                  flexShrink: 0,
                }}>
                <svg
                  width="12"
                  height="12"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                  strokeLinejoin="round">
                  <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
                  <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
                </svg>
                <span>{copied ? 'Copied' : 'Copy'}</span>
              </button>
            </HStack>
          </VStack>
        </VStack>
      </VStack>
    </VStack>
  );
}
