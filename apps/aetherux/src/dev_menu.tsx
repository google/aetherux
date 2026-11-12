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
  title: 'Aether Dev Menu',
  description: 'In-app developer menu for reloading layout and returning to launcher.',
};

/**
 * Lean, declarative Aether TSX Developer Menu.
 * Supports the core developer actions: Reload Layout and Return to Launcher.
 */
export default function DevMenuScreen() {
  const router = useRouter();
  const { i18n } = useTranslation();

  const handleReload = () => {
    Aether.haptics('impact');
    router.reload();
  };

  const handleReturnHome = () => {
    Aether.haptics('impact');
    router.push('/index');
  };

  const handleDismiss = () => {
    router.back();
  };

  return (
    <main
      id="dev_menu_root"
      style={{
        padding: '24px 16px',
        minHeight: '100%',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        backgroundColor: 'var(--color-surface)',
      }}>
      <VStack
        style={{
          maxWidth: 420,
          width: '100%',
          padding: 24,
          borderRadius: 'var(--radius-lg, 16px)',
          backgroundColor: 'var(--color-surface-container, #ffffff)',
          border: '1px solid var(--color-border, #e5e7eb)',
          boxShadow: '0 12px 32px rgba(0, 0, 0, 0.12)',
          gap: 18,
          textAlign: 'center',
        }}>
        {/* Header */}
        <VStack style={{ gap: 6, alignItems: 'center' }}>
          <span style={{ fontSize: 'var(--text-3xl, 32px)' }}>⚡</span>
          <h2 style={{ margin: 0, fontSize: 'var(--text-xl, 20px)', fontWeight: '700' }}>
            Aether Developer Menu
          </h2>
          <p
            style={{
              margin: 0,
              fontSize: 'var(--text-xs, 12px)',
              color: 'var(--color-text-muted, #6b7280)',
            }}>
            Active Session and Controls
          </p>
        </VStack>

        {/* Actions */}
        <VStack style={{ gap: 10, width: '100%', marginTop: 8 }}>
          <Button
            variant="primary"
            size="lg"
            onClick={handleReload}
            style={{ width: '100%' }}>
            🔄 Reload layout
          </Button>

          <Button
            variant="secondary"
            size="lg"
            onClick={handleReturnHome}
            style={{ width: '100%' }}>
            🏠 Return to launcher
          </Button>

          <Button
            variant="ghost"
            size="md"
            onClick={handleDismiss}
            style={{ width: '100%', marginTop: 4 }}>
            Dismiss
          </Button>
        </VStack>

        {/* Pseudo-locales: en-XA surfaces hardcoded strings, ar-XB physical layout */}
        <VStack id="dev_menu_pseudo_locales" style={{ gap: 8, width: '100%' }}>
          <span
            style={{
              fontSize: 'var(--text-xs, 12px)',
              color: 'var(--color-text-muted, #6b7280)',
            }}>
            Pseudo-locales
          </span>
          <HStack style={{ gap: 8, justifyContent: 'center', flexWrap: 'wrap' }}>
            <Button variant="secondary" size="sm" onClick={() => i18n.changeLanguage('en-XA')}>
              en-XA
            </Button>
            <Button variant="secondary" size="sm" onClick={() => i18n.changeLanguage('ar-XB')}>
              ar-XB
            </Button>
            <Button variant="ghost" size="sm" onClick={() => i18n.changeLanguage()}>
              Device default
            </Button>
          </HStack>
        </VStack>
      </VStack>
    </main>
  );
}
