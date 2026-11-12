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

import TutorialHeader from './TutorialHeader';

export interface ComponentGalleryProps {
  switchState?: boolean;
  checkboxNotifications?: boolean;
  checkboxAnalytics?: boolean;
  sliderVolume?: number;
  selectedFrequency?: string;
  selectedDate?: string;
  selectedPlan?: string;
  drawerOpen?: boolean;
  sys?: {theme: string; scale: string; platform: string};
}

export const metadata = {
  title: 'Lesson 13: Standard components gallery',
  description: 'Explore the complete standard UI component library in Aether.',
};

export default function ComponentGallery(props: ComponentGalleryProps) {
  const [switchState, setSwitchState] = useState(true);
  const [checkboxNotifications, setCheckboxNotifications] = useState(true);
  const [checkboxAnalytics, setCheckboxAnalytics] = useState(false);
  const [sliderVolume, setSliderVolume] = useState(75);
  const [selectedFrequency, setSelectedFrequency] = useState('Weekly');
  const [selectedPlan, setSelectedPlan] = useState('Enterprise');
  const [selectedDate, setSelectedDate] = useState('2026-08-17');
  const [drawerOpen, setDrawerOpen] = useState(false);

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader prevPath="12_streaming_ssr" nextPath="14_offline" />

        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack style={{padding: 16, gap: 16}}>
            {/* Header introduction card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h1 className="tutorial-title-large">
                  Lesson 13: Standard components gallery
                </h1>
                <p className="tutorial-body-medium">
                  Explore Aether's suite of multiplatform standard components.
                  All primitives render with native fidelity across Android
                  Jetpack Compose, iOS SwiftUI, and Web HTML.
                </p>
              </VStack>
            </div>

            {/* Section 1: Interactive toggles and form controls */}
            <h2 className="tutorial-title-medium">
              Interactive toggles and form controls
            </h2>
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 16}}>
                {/* Switch control */}
                <HStack
                  style={{
                    justifyContent: 'space-between',
                    alignItems: 'center',
                  }}>
                  <VStack style={{gap: 2}}>
                    <span
                      style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                      System notifications
                    </span>
                    <span
                      style={{
                        fontSize: 'var(--text-xs)',
                        color: 'var(--color-text-muted)',
                        lineHeight: 'var(--leading-normal)',
                      }}>
                      Enable push notifications and live alerts
                    </span>
                  </VStack>
                  <Switch
                    checked={switchState}
                    aria-label="System notifications"
                    onChange={(e: any) => setSwitchState(e.target.checked)}
                  />
                </HStack>

                <div
                  style={{height: 1, backgroundColor: 'var(--color-border)'}}
                />

                {/* Checkboxes */}
                <VStack style={{gap: 8}}>
                  <span
                    style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                    Data and privacy preferences
                  </span>
                  <Checkbox
                    checked={checkboxNotifications}
                    label="Allow real-time background sync"
                    onChange={(e: any) =>
                      setCheckboxNotifications(e.target.checked)
                    }
                  />
                  <Checkbox
                    checked={checkboxAnalytics}
                    label="Share anonymous performance metrics"
                    onChange={(e: any) =>
                      setCheckboxAnalytics(e.target.checked)
                    }
                  />
                </VStack>

                <div
                  style={{height: 1, backgroundColor: 'var(--color-border)'}}
                />

                {/* Slider */}
                <VStack style={{gap: 6}}>
                  <HStack
                    style={{
                      justifyContent: 'space-between',
                      alignItems: 'center',
                    }}>
                    <span
                      style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                      Output volume
                    </span>
                    <span
                      style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                      {`${sliderVolume}%`}
                    </span>
                  </HStack>
                  <Slider
                    value={sliderVolume}
                    min={0}
                    max={100}
                    step={5}
                    onChange={(e: any) => setSliderVolume(e.target.value)}
                  />
                </VStack>

                <div
                  style={{height: 1, backgroundColor: 'var(--color-border)'}}
                />

                {/* Segmented control */}
                <VStack style={{gap: 8}}>
                  <span
                    style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                    Sync frequency
                  </span>
                  <SegmentedControl
                    value={selectedFrequency}
                    options={['Daily', 'Weekly', 'Monthly']}
                    onChange={(e: any) => setSelectedFrequency(e.target.value)}
                  />
                </VStack>
              </VStack>
            </div>

            {/* Section 2: Selection pickers and inputs */}
            <h2 className="tutorial-title-medium">
              Selection pickers and inputs
            </h2>
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 16}}>
                {/* Dropdown / picker */}
                <VStack style={{gap: 6}}>
                  <span
                    style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                    Subscription tier
                  </span>
                  <Picker
                    value={selectedPlan}
                    options={['Starter', 'Professional', 'Enterprise']}
                    onChange={(e: any) => setSelectedPlan(e.target.value)}
                    style={{alignSelf: 'flex-start'}}
                  />
                </VStack>

                {/* Date picker */}
                <VStack style={{gap: 6}}>
                  <span
                    style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                    Deployment target date
                  </span>
                  <DatePicker
                    value={selectedDate}
                    placeholder="YYYY-MM-DD"
                    onChange={(e: any) => setSelectedDate(e.target.value)}
                    style={{alignSelf: 'flex-start'}}
                  />
                </VStack>
              </VStack>
            </div>

            {/* Section 3: Progress bars vs. threshold gauges */}
            <h2 className="tutorial-title-medium">
              Progress bars vs. threshold gauges
            </h2>
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 16}}>
                {/* Progress bars */}
                <VStack style={{gap: 12}}>
                  <VStack style={{gap: 2}}>
                    <span
                      style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                      Task completion (&lt;progress&gt;)
                    </span>
                    <span
                      style={{
                        fontSize: 'var(--text-xs)',
                        color: 'var(--color-text-muted)',
                        lineHeight: 'var(--leading-normal)',
                      }}>
                      Tracks 0-100% completion in primary accent blue, or
                      animates continuously when indeterminate.
                    </span>
                  </VStack>

                  {/* Determinate progress */}
                  <VStack style={{gap: 6}}>
                    <HStack style={{justifyContent: 'space-between'}}>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        Determinate progress (linked to Output volume)
                      </span>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        {`${sliderVolume}%`}
                      </span>
                    </HStack>
                    <progress
                      value={sliderVolume}
                      max={100}
                      style={{width: '100%'}}
                    />
                  </VStack>

                  {/* Indeterminate progress */}
                  <VStack style={{gap: 6}}>
                    <HStack style={{justifyContent: 'space-between'}}>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        Indeterminate progress (background sync in flight)
                      </span>
                      <span
                        style={{
                          fontSize: 'var(--text-xs)',
                          color: 'var(--color-text-muted)',
                          lineHeight: 'var(--leading-normal)',
                        }}>
                        In flight...
                      </span>
                    </HStack>
                    <progress max={100} style={{width: '100%'}} />
                  </VStack>

                  {/* Spinner */}
                  <HStack
                    style={{
                      justifyContent: 'space-between',
                      alignItems: 'center',
                    }}>
                    <span
                      style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                      Spinner (&lt;ActivityIndicator&gt;)
                    </span>
                    <ActivityIndicator size="small" />
                  </HStack>
                </VStack>

                <div
                  style={{height: 1, backgroundColor: 'var(--color-border)'}}
                />

                {/* Meter gauges */}
                <VStack style={{gap: 12}}>
                  <VStack style={{gap: 2}}>
                    <span
                      style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                      Threshold gauges (&lt;meter&gt;)
                    </span>
                    <span
                      style={{
                        fontSize: 'var(--text-xs)',
                        color: 'var(--color-text-muted)',
                        lineHeight: 'var(--leading-normal)',
                      }}>
                      Measures a scalar value against low (50%), high (80%), and
                      optimum (20%) bounds, automatically coloring the bar by
                      threshold zone.
                    </span>
                  </VStack>

                  <VStack style={{gap: 6}}>
                    <HStack style={{justifyContent: 'space-between'}}>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        CPU load (Optimal zone)
                      </span>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        32%
                      </span>
                    </HStack>
                    <meter
                      value={32}
                      min={0}
                      max={100}
                      low={50}
                      high={80}
                      optimum={20}
                      style={{width: '100%'}}
                    />
                  </VStack>

                  <VStack style={{gap: 6}}>
                    <HStack style={{justifyContent: 'space-between'}}>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        Memory pressure (Suboptimal warning zone)
                      </span>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        68%
                      </span>
                    </HStack>
                    <meter
                      value={68}
                      min={0}
                      max={100}
                      low={50}
                      high={80}
                      optimum={20}
                      style={{width: '100%'}}
                    />
                  </VStack>

                  <VStack style={{gap: 6}}>
                    <HStack style={{justifyContent: 'space-between'}}>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        Disk usage (Critical breached zone)
                      </span>
                      <span
                        style={{fontSize: 'var(--text-sm)', fontWeight: '500'}}>
                        94%
                      </span>
                    </HStack>
                    <meter
                      value={94}
                      min={0}
                      max={100}
                      low={50}
                      high={80}
                      optimum={20}
                      style={{width: '100%'}}
                    />
                  </VStack>
                </VStack>
              </VStack>
            </div>

            {/* Section 4: Disclosure and modal side sheet */}
            <h2 className="tutorial-title-medium">
              Disclosure and modal side sheet
            </h2>
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 16}}>
                {/* Details & Summary */}
                <details className="tutorial-details-card" open>
                  <summary
                    style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                    Cluster deployment configuration details
                  </summary>
                  <div
                    style={{
                      paddingTop: 8,
                      fontSize: 'var(--text-sm)',
                      lineHeight: 'var(--leading-normal)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Worker replicas configured across 3 availability zones with
                    automated health probing and failover routing.
                  </div>
                </details>

                <div
                  style={{height: 1, backgroundColor: 'var(--color-border)'}}
                />

                {/* Drawer trigger and overlay */}
                <VStack style={{gap: 8}}>
                  <span
                    style={{fontWeight: 'bold', fontSize: 'var(--text-sm)'}}>
                    Contextual side sheet (&lt;Drawer
                    direction=&quot;right&quot;&gt;)
                  </span>
                  <span
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                      lineHeight: 'var(--leading-normal)',
                    }}>
                    Trailing-edge modal sheet for contextual inspectors,
                    filters, and secondary details with backdrop dismissal.
                  </span>
                  <Button
                    onClick={() => setDrawerOpen(true)}
                    variant="outline"
                    size="md"
                    style={{alignSelf: 'flex-start', maxWidth: '100%'}}>
                    Open inspector sheet
                  </Button>

                  <Drawer open={drawerOpen} direction="right">
                    <VStack style={{padding: 20, gap: 16, width: 280}}>
                      <h3
                        style={{
                          fontSize: 'var(--text-lg)',
                          fontWeight: 'bold',
                          margin: 0,
                        }}>
                        Cluster inspector
                      </h3>
                      <p style={{fontSize: 'var(--text-sm)', margin: 0}}>
                        Trailing-edge side sheet for contextual diagnostics and
                        secondary controls without leaving the current screen.
                      </p>
                      <Button
                        onClick={() => setDrawerOpen(false)}
                        variant="secondary"
                        size="sm"
                        style={{alignSelf: 'flex-start'}}>
                        Close inspector
                      </Button>
                    </VStack>
                  </Drawer>
                </VStack>
              </VStack>
            </div>

            {/* Section 5: Tabular data elements */}
            <h2 className="tutorial-title-medium">
              Tabular data and responsive tables
            </h2>
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <div className="table-responsive">
                  <table style={{width: '100%'}}>
                    <caption style={{fontWeight: 'bold', padding: 8}}>
                      Regional Infrastructure Performance
                    </caption>
                    <colgroup>
                      <col style={{width: '30%'}} />
                      <col style={{width: '25%'}} />
                      <col style={{width: '25%'}} />
                      <col style={{width: '20%'}} />
                    </colgroup>
                    <thead>
                      <tr>
                        <th scope="col">Region</th>
                        <th scope="col">Uptime</th>
                        <th scope="col">Latency</th>
                        <th scope="col">Status</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr>
                        <th scope="row">us-central1</th>
                        <td>99.99%</td>
                        <td>12ms</td>
                        <td>Active</td>
                      </tr>
                      <tr>
                        <th scope="row">europe-west1</th>
                        <td>99.95%</td>
                        <td>24ms</td>
                        <td>Active</td>
                      </tr>
                      <tr>
                        <th scope="row">asia-east1</th>
                        <td>99.98%</td>
                        <td>48ms</td>
                        <td>Active</td>
                      </tr>
                    </tbody>
                    <tfoot>
                      <tr>
                        <th scope="row">Global Average</th>
                        <td colSpan={2}>99.97% (28ms avg)</td>
                        <td>Healthy</td>
                      </tr>
                    </tfoot>
                  </table>
                </div>
              </VStack>
            </div>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
