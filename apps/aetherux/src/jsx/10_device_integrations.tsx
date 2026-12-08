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

import {CameraView} from 'expo-camera';
import * as Clipboard from 'expo-clipboard';
import * as Haptics from 'expo-haptics';
import {useRef, useState} from 'react';
import {Alert, Platform} from 'react-native';

import TutorialHeader from './TutorialHeader';

export const metadata = {
  title: 'Lesson 10: Device and OS integrations',
  description:
    'Native haptics, biometrics, camera/QR scanning, native sharing, and platform APIs in Aether.',
};

export default function DeviceIntegrationsDemo() {
  const [clipboardStatus, setClipboardStatus] = useState('');
  const [dialogResult, setDialogResult] = useState('No action triggered yet.');
  const [showInpageModal, setShowInpageModal] = useState(false);
  const [targetInputField, setTargetInputField] = useState('');
  const [cameraFacing, setCameraFacing] = useState<'back' | 'front'>('back');
  const [showLiveCamera, setShowLiveCamera] = useState(false);
  const [cameraBarcode, setCameraBarcode] = useState('');
  const inputRef = useRef<HTMLInputElement>(null);

  const handleDialogConfirm = () => {
    setDialogResult('✅ Dialog changes confirmed!');
    Aether.haptics('success');
  };

  return (
    <main>
      <VStack id="root_scope" className="tutorial-screen-container">
        {/* Dynamic Navigation Header */}
        <TutorialHeader prevPath="09_todomvc" nextPath="11_inpage_navigation" />

        {/* Main content */}
        <ScrollView
          style={{flexDirection: 'column', flexGrow: 1, width: '100%'}}>
          <VStack className="tutorial-column"
            style={{
              gap: 16,
              padding: 16,
              width: '100%',
            }}>
            {/* Lesson Intro Card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h1 className="tutorial-title-large">
                  Lesson 10: Device and OS integrations
                </h1>
                <p className="tutorial-body-medium">
                  Test hardware and system integrations across Android, iOS,
                  macOS, Windows, and Web using Web Standards, Expo, React
                  Native, or Canonical Aether.
                </p>
                <span
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                  }}>
                  Running on platform: <strong>{Platform.OS}</strong>
                </span>
              </VStack>
            </div>

            {/* Haptic feedback Section */}
            <VStack
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
                gap: 12,
              }}>
              <h2 className="tutorial-title-medium">Haptic feedback</h2>
              <p
                style={{
                  fontSize: 'var(--text-xs)',
                  color: 'var(--color-text-muted)',
                  margin: 0,
                }}>
                Trigger vibrations using Web Standards (
                <code>navigator.vibrate</code>), Expo (<code>Haptics.*</code>),
                or Aether (<code>Aether.haptics(...)</code>).
              </p>
              <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => navigator.vibrate([10, 30, 20])}>
                  Vibrate (Web)
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() =>
                    Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Heavy)
                  }>
                  Heavy Impact (Expo)
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() =>
                    Haptics.notificationAsync(
                      Haptics.NotificationFeedbackType.Success,
                    )
                  }>
                  Success (Expo)
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => Aether.haptics('error')}>
                  Error Haptic (Aether)
                </Button>
              </HStack>
            </VStack>

            {/* Share and clipboard Section */}
            <VStack
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
                gap: 12,
              }}>
              <h2 className="tutorial-title-medium">Share and clipboard</h2>
              <p
                style={{
                  fontSize: 'var(--text-xs)',
                  color: 'var(--color-text-muted)',
                  margin: 0,
                }}>
                Access system clipboard and native sharing via standard{' '}
                <code>navigator</code>, Expo <code>Clipboard</code>, or Aether.
              </p>
              <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() =>
                    navigator.share
                      ? navigator.share({
                          title: 'Aether UX Web',
                          url: 'https://aetherux.dev',
                        })
                      : Aether.share({
                          title: 'Aether UX Web',
                          url: 'https://aetherux.dev',
                        })
                  }>
                  Share Link
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    navigator.clipboard.writeText('Aether Web Standard Code');
                    Aether.haptics('success');
                    setClipboardStatus(
                      '✅ Copied "Aether Web Standard Code" to clipboard!',
                    );
                    setTimeout(() => setClipboardStatus(''), 2000);
                  }}>
                  Copy Text (Web)
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    Clipboard.setStringAsync('Expo Clipboard Text');
                    Haptics.selectionAsync();
                    setClipboardStatus(
                      '✅ Copied "Expo Clipboard Text" to clipboard!',
                    );
                    setTimeout(() => setClipboardStatus(''), 2000);
                  }}>
                  Copy Text (Expo)
                </Button>
              </HStack>
              {clipboardStatus.length > 0 && (
                <span
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-primary)',
                  }}>
                  {clipboardStatus}
                </span>
              )}
            </VStack>

            {/* 3. Focus & Inputs Section */}
            <VStack
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
                gap: 12,
              }}>
              <h2 className="tutorial-title-medium">
                Programmatic field focus
              </h2>
              <HStack style={{gap: 8, alignItems: 'center'}}>
                <input
                  id="target_input_field"
                  ref={inputRef}
                  type="text"
                  placeholder="Type anything here"
                  value={targetInputField}
                  onChange={(e: any) => setTargetInputField(e.target.value)}
                  style={{flex: 1}}
                />
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => inputRef.current?.focus()}>
                  Focus input
                </Button>
              </HStack>
            </VStack>

            {/* 4. Native Alerts Dialogs */}
            <VStack
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
                gap: 12,
              }}>
              <h2 className="tutorial-title-medium">System modal dialog</h2>
              <span
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-primary)',
                }}>
                {dialogResult}
              </span>
              <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() =>
                    Aether.dialog.show(
                      'Unsaved Changes',
                      'Do you want to save your progress?',
                      [
                        {text: 'Confirm', action: handleDialogConfirm},
                        {text: 'Cancel', action: () => {}},
                      ],
                    )
                  }>
                  Confirm Dialog (Aether)
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() =>
                    Alert.alert(
                      'React Native Alert',
                      'Triggered natively across platforms!',
                    )
                  }>
                  System Alert (RN)
                </Button>
              </HStack>
            </VStack>

            {/* In-page modal dialog */}
            <VStack
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
                gap: 12,
              }}>
              <h2 className="tutorial-title-medium">In-page modal dialog</h2>
              <p
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-text-muted)',
                  margin: 0,
                }}>
                This declarative in-page overlay renders directly in the
                component tree.
              </p>
              <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setShowInpageModal(true)}>
                  Open in-page modal
                </Button>
              </HStack>

              <Dialog
                open={showInpageModal}
                className="tutorial-dialog"
                aria-modal="true">
                <VStack
                  style={{
                    backgroundColor: 'var(--color-surface)',
                    borderRadius: 12,
                    padding: 20,
                    border: '1px solid var(--color-border)',
                    gap: 12,
                    maxWidth: 320,
                    width: '90%',
                  }}>
                  <h2 className="tutorial-title-medium">
                    In-page modal component
                  </h2>
                  <p className="tutorial-body-medium">
                    This is a custom declarative modal dialog rendered directly
                    inside the Aether component tree.
                  </p>
                  <HStack style={{justifyContent: 'flex-end', marginTop: 8}}>
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => setShowInpageModal(false)}>
                      Close modal
                    </Button>
                  </HStack>
                </VStack>
              </Dialog>
            </VStack>

            {/* 6. Live Camera & Viewfinder (Expo CameraView) */}
            <VStack
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
                gap: 12,
              }}>
              <h2 className="tutorial-title-medium">
                Live camera and viewfinder (&lt;CameraView&gt;)
              </h2>
              <p
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-text-muted)',
                  margin: 0,
                }}>
                Cross-platform Expo <code>&lt;CameraView&gt;</code> compiling to
                native camera surface on mobile and zero-VDOM video stream on
                Web.
              </p>
              <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setShowLiveCamera(!showLiveCamera)}>
                  {showLiveCamera ? 'Hide camera' : 'Show live camera'}
                </Button>
                {/* prettier-ignore */}
                {showLiveCamera && (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                      setCameraFacing(
                        cameraFacing === 'back' ? 'front' : 'back',
                      )
                    }>
                    Switch to {cameraFacing === 'back' ? 'Front' : 'Back'}{' '}
                    Camera
                  </Button>
                )}
              </HStack>
              {showLiveCamera && (
                <div
                  style={{
                    width: '100%',
                    height: '240px',
                    borderRadius: 12,
                    overflow: 'hidden',
                    border: '1px solid var(--color-border)',
                  }}>
                  <CameraView
                    style={{width: '100%', height: '100%'}}
                    facing={cameraFacing}
                    onBarcodeScanned={(res: any) => {
                      setCameraBarcode(res?.data || 'Detected barcode');
                      Aether.haptics('success');
                    }}>
                    <VStack
                      style={{
                        position: 'absolute',
                        bottom: 12,
                        left: 12,
                        right: 12,
                        padding: 8,
                        backgroundColor: 'rgba(0,0,0,0.6)',
                        borderRadius: 8,
                      }}>
                      <span
                        style={{
                          color: '#ffffff',
                          fontSize: 'var(--text-xs)',
                          textAlign: 'center',
                        }}>
                        {cameraBarcode
                          ? `Scanned: ${cameraBarcode}`
                          : `Live Viewfinder (${cameraFacing} camera)`}
                      </span>
                    </VStack>
                  </CameraView>
                </div>
              )}
            </VStack>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
