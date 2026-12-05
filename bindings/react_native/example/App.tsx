/**
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

// The example app's only screen: an Aether surface below a React Native
// header, with state, host calls, and navigation wired both ways. setup.sh
// copies this file over the template's App.tsx.

import {AetherHost} from '@aetherux/react-native';
import React from 'react';
import {Button, Platform, SafeAreaView, StyleSheet, Text, View} from 'react-native';

// A route on a local Aether dev server (`bin/aether dev`). The Android
// emulator reaches the host machine at 10.0.2.2.
const SOURCE =
  Platform.OS === 'android'
    ? 'http://10.0.2.2:8080/index'
    : 'http://127.0.0.1:8080/index';

/** The example app's root component, which React Native's template registers. */
export default function App(): React.JSX.Element {
  const [count, setCount] = React.useState(0);
  const [lastEvent, setLastEvent] = React.useState('none');

  return (
    <SafeAreaView style={styles.screen}>
      <View style={styles.header}>
        <Text style={styles.title}>Aether in React Native</Text>
        <Text testID="last-event">Last event: {lastEvent}</Text>
        <Button title={`Count: ${count}`} onPress={() => setCount((c) => c + 1)} />
      </View>
      <AetherHost
        testID="aether-surface"
        style={styles.surface}
        source={SOURCE}
        trust="trusted"
        state={{'example.count': count}}
        watchKeys={['example.count']}
        onStateChange={(key, value) => setLastEvent(`state ${key}=${value}`)}
        hostFunctions={['example.ping']}
        onHostCall={(name, args) => setLastEvent(`host ${name} ${JSON.stringify(args)}`)}
        onNavigate={(url) => setLastEvent(`navigate ${url}`)}
        onError={(message) => setLastEvent(`error ${message}`)}
      />
    </SafeAreaView>
  );
}

const styles = StyleSheet.create({
  screen: {flex: 1},
  header: {padding: 16, gap: 8},
  title: {fontSize: 20, fontWeight: '600'},
  surface: {flex: 1},
});
