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


export interface ErrorScreenProps {
  statusCode?: number | string;
  title?: string;
  message?: string;
  details?: string;
  path?: string;
  sys?: {
    theme?: string;
    platform?: string;
    scale?: string;
  };
}

export default function ErrorScreen(props: ErrorScreenProps) {
  const isDark = props?.sys?.theme === 'dark';
  const statusCode =
    props?.statusCode ||
    (typeof window !== 'undefined' && window.location.pathname.includes('404')
      ? 404
      : 404);
  const is404 = statusCode === 404 || statusCode === '404';

  const defaultTitle = is404 ? 'Page Not Found' : 'Something Went Wrong';
  const defaultMessage = is404
    ? "The layout or route you are looking for doesn't exist, has been moved, or is temporarily unavailable."
    : 'An unexpected error occurred while rendering or processing this layout.';

  const displayTitle = props?.title || defaultTitle;
  const displayMessage = props?.message || defaultMessage;
  const displayCode = String(statusCode || '404');

  // Self-contained, robust theme colors with CSS variable overrides
  const bg = isDark ? '#0f172a' : '#f8fafc';
  const surface = isDark ? '#1e293b' : '#ffffff';
  const text = isDark ? '#f8fafc' : '#0f172a';
  const textMuted = isDark ? '#94a3b8' : '#64748b';
  const border = isDark ? 'rgba(255, 255, 255, 0.1)' : 'rgba(0, 0, 0, 0.08)';
  const primary = '#0284c7';
  const primaryText = '#ffffff';
  const errorColor = '#ef4444';

  return (
    <Screen title={displayTitle}>
      <Stack
        id="error_screen_root"
        direction="column"
        style={{
          minHeight: '100vh',
          width: '100%',
          backgroundColor: `var(--color-background, ${bg})`,
          color: `var(--color-text, ${text})`,
          alignItems: 'center',
          justifyContent: 'center',
          padding: '24px',
          fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
        }}>
        <Stack
          direction="column"
          style={{
            maxWidth: '500px',
            width: '100%',
            backgroundColor: `var(--color-surface, ${surface})`,
            borderRadius: '16px',
            padding: '36px 28px',
            alignItems: 'center',
            textAlign: 'center',
            gap: '20px',
            border: `1px solid var(--color-border, ${border})`,
            boxShadow: isDark
              ? '0 20px 40px rgba(0, 0, 0, 0.4)'
              : '0 10px 30px rgba(0, 0, 0, 0.08)',
          }}>
          {/* Status Badge & Icon */}
          <Stack
            direction="column"
            style={{
              alignItems: 'center',
              gap: '12px',
            }}>
            <Box
              style={{
                width: '68px',
                height: '68px',
                borderRadius: '50%',
                backgroundColor: is404
                  ? (isDark ? 'rgba(2, 132, 199, 0.2)' : 'rgba(2, 132, 199, 0.1)')
                  : (isDark ? 'rgba(239, 68, 68, 0.2)' : 'rgba(239, 68, 68, 0.1)'),
                alignItems: 'center',
                justifyContent: 'center',
                fontSize: '32px',
              }}>
              <Text>{is404 ? '🧭' : '⚠️'}</Text>
            </Box>
            <Text
              style={{
                fontSize: '36px',
                fontWeight: '800',
                letterSpacing: '-1px',
                color: is404
                  ? `var(--color-primary, ${primary})`
                  : `var(--color-error, ${errorColor})`,
              }}>
              {displayCode}
            </Text>
          </Stack>

          {/* Heading and Description */}
          <Stack direction="column" style={{ gap: '8px', alignItems: 'center' }}>
            <Text
              style={{
                fontSize: '22px',
                fontWeight: '700',
                color: `var(--color-text, ${text})`,
              }}>
              {displayTitle}
            </Text>
            <Text
              style={{
                fontSize: '14px',
                lineHeight: '22px',
                color: `var(--color-text-muted, ${textMuted})`,
                maxWidth: '380px',
              }}>
              {displayMessage}
            </Text>
          </Stack>

          {/* Details / Path info if available */}
          {props?.details && (
            <Box
              style={{
                width: '100%',
                padding: '12px',
                backgroundColor: isDark ? 'rgba(0, 0, 0, 0.3)' : 'rgba(0, 0, 0, 0.04)',
                borderRadius: '8px',
                border: `1px solid var(--color-border, ${border})`,
                textAlign: 'left',
              }}>
              <Text
                style={{
                  fontSize: '12px',
                  fontFamily: 'monospace',
                  color: `var(--color-error, ${errorColor})`,
                  wordBreak: 'break-all',
                }}>
                {props.details}
              </Text>
            </Box>
          )}

          {/* Action Buttons */}
          <Stack
            direction="horizontal"
            style={{
              gap: '12px',
              width: '100%',
              marginTop: '12px',
              justifyContent: 'center',
            }}>
            <Box
              className="clickable"
              onTap={() => Aether.navigate('/')}
              style={{
                flexGrow: 1,
                padding: '12px 20px',
                backgroundColor: `var(--color-primary, ${primary})`,
                borderRadius: '8px',
                alignItems: 'center',
                justifyContent: 'center',
                cursor: 'pointer',
                hoverStyle: { opacity: 0.9, transform: 'translateY(-1px)' },
                pressedStyle: { transform: 'scale(0.98)' },
              }}>
              <Text
                style={{
                  color: primaryText,
                  fontSize: '14px',
                  fontWeight: '600',
                }}>
                Back to Home ➔
              </Text>
            </Box>
            <Box
              className="clickable"
              onTap={() => Aether.revalidate?.()}
              style={{
                padding: '12px 18px',
                backgroundColor: isDark ? 'rgba(255, 255, 255, 0.08)' : 'rgba(0, 0, 0, 0.05)',
                borderRadius: '8px',
                alignItems: 'center',
                justifyContent: 'center',
                cursor: 'pointer',
                border: `1px solid var(--color-border, ${border})`,
                hoverStyle: { opacity: 0.8 },
                pressedStyle: { transform: 'scale(0.98)' },
              }}>
              <Text
                style={{
                  color: `var(--color-text, ${text})`,
                  fontSize: '14px',
                  fontWeight: '500',
                }}>
                ↻ Reload
              </Text>
            </Box>
          </Stack>
        </Stack>
      </Stack>
    </Screen>
  );
}
