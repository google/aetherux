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

import 'package:aether_flutter/aether_annotations.dart';
import 'package:flutter/material.dart';
import 'package:syncfusion_flutter_gauges/gauges.dart';
import 'package:two_dimensional_scrollables/two_dimensional_scrollables.dart';

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 13: Standard components gallery',
  description: 'Explore the complete standard UI component library in Aether.',
)
class ComponentGalleryScreen extends StatefulWidget {
  const ComponentGalleryScreen({super.key});

  @override
  State<ComponentGalleryScreen> createState() => _ComponentGalleryScreenState();
}

class _ComponentGalleryScreenState extends State<ComponentGalleryScreen> {
  bool switchState = true;
  bool checkboxNotifications = true;
  bool checkboxAnalytics = false;
  int sliderVolume = 75;
  String selectedFrequency = 'Weekly';
  String selectedPlan = 'Enterprise';
  String selectedDate = '2026-08-17';
  bool drawerOpen = false;
  final _scaffoldKey = GlobalKey<ScaffoldState>();

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      key: _scaffoldKey,
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      onEndDrawerChanged: (isOpened) => setState(() => drawerOpen = isOpened),
      endDrawer: Drawer(
        child: Container(
          width: 280,
          padding: const EdgeInsets.all(20),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: 16,
            children: [
              Text('Cluster inspector', style: theme.textTheme.titleSmall),
              Text(
                'Trailing-edge side sheet for contextual diagnostics and secondary controls without leaving the current screen.',
                style: theme.textTheme.bodyMedium,
              ),
              FilledButton.tonal(
                style: FilledButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                ),
                onPressed: () => Navigator.of(context).pop(),
                child: const Text('Close inspector'),
              ),
            ],
          ),
        ),
      ),
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '12_streaming_ssr',
            nextPath: '14_offline',
          ),
          Expanded(
            child: SingleChildScrollView(
              child: TutorialColumn(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 16,
                  children: [
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Lesson 13: Standard components gallery',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            "Explore Aether's suite of multiplatform standard components. All primitives render with native fidelity across Android Jetpack Compose, iOS SwiftUI, and Web HTML.",
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Interactive toggles and form controls',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 16,
                        children: [
                          Row(
                            mainAxisAlignment: MainAxisAlignment.spaceBetween,
                            children: [
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 2,
                                children: [
                                  const Text(
                                    'System notifications',
                                    style: kLabelBoldStyle,
                                  ),
                                  Text(
                                    'Enable push notifications and live alerts',
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Semantics(
                                label: 'System notifications',
                                child: Switch(
                                  value: switchState,
                                  onChanged: (val) =>
                                      setState(() => switchState = val),
                                ),
                              ),
                            ],
                          ),
                          const Divider(),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 8,
                            children: [
                              const Text(
                                'Data and privacy preferences',
                                style: kLabelBoldStyle,
                              ),
                              CheckboxListTile(
                                value: checkboxNotifications,
                                title: const Text(
                                  'Allow real-time background sync',
                                ),
                                controlAffinity:
                                    ListTileControlAffinity.leading,
                                contentPadding: EdgeInsets.zero,
                                onChanged: (val) => setState(
                                  () => checkboxNotifications = val ?? false,
                                ),
                              ),
                              CheckboxListTile(
                                value: checkboxAnalytics,
                                title: const Text(
                                  'Share anonymous performance metrics',
                                ),
                                controlAffinity:
                                    ListTileControlAffinity.leading,
                                contentPadding: EdgeInsets.zero,
                                onChanged: (val) => setState(
                                  () => checkboxAnalytics = val ?? false,
                                ),
                              ),
                            ],
                          ),
                          const Divider(),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 6,
                            children: [
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                children: [
                                  const Text(
                                    'Output volume',
                                    style: kLabelBoldStyle,
                                  ),
                                  Text(
                                    '$sliderVolume%',
                                    style: kLabelSemiboldStyle,
                                  ),
                                ],
                              ),
                              Slider(
                                value: sliderVolume.toDouble(),
                                min: 0,
                                max: 100,
                                divisions: 20,
                                onChanged: (val) =>
                                    setState(() => sliderVolume = val.round()),
                              ),
                            ],
                          ),
                          const Divider(),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 8,
                            children: [
                              const Text(
                                'Sync frequency',
                                style: kLabelBoldStyle,
                              ),
                              SegmentedButton<String>(
                                segments: const [
                                  ButtonSegment(
                                    value: 'Daily',
                                    label: Text('Daily'),
                                  ),
                                  ButtonSegment(
                                    value: 'Weekly',
                                    label: Text('Weekly'),
                                  ),
                                  ButtonSegment(
                                    value: 'Monthly',
                                    label: Text('Monthly'),
                                  ),
                                ],
                                selected: {selectedFrequency},
                                onSelectionChanged: (selection) => setState(
                                  () => selectedFrequency = selection.first,
                                ),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Selection pickers and inputs',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 16,
                        children: [
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 6,
                            children: [
                              const Text(
                                'Subscription tier',
                                style: kLabelBoldStyle,
                              ),
                              DropdownButton<String>(
                                value: selectedPlan,
                                items:
                                    const [
                                          'Starter',
                                          'Professional',
                                          'Enterprise',
                                        ]
                                        .map(
                                          (plan) => DropdownMenuItem(
                                            value: plan,
                                            child: Text(plan),
                                          ),
                                        )
                                        .toList(),
                                onChanged: (val) => setState(
                                  () => selectedPlan = val ?? 'Enterprise',
                                ),
                              ),
                            ],
                          ),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 6,
                            children: [
                              const Text(
                                'Deployment target date',
                                style: kLabelBoldStyle,
                              ),
                              InputDatePickerFormField(
                                initialDate: DateTime.parse(selectedDate),
                                firstDate: DateTime(2020),
                                lastDate: DateTime(2030),
                                fieldHintText: 'YYYY-MM-DD',
                                onDateSubmitted: (date) => setState(
                                  () => selectedDate = date
                                      .toIso8601String()
                                      .substring(0, 10),
                                ),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Progress bars vs. threshold gauges',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 16,
                        children: [
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 12,
                            children: [
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 2,
                                children: [
                                  const Text(
                                    'Task completion (<progress>)',
                                    style: kLabelBoldStyle,
                                  ),
                                  Text(
                                    'Tracks 0-100% completion in primary accent blue, or animates continuously when indeterminate.',
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 6,
                                children: [
                                  Row(
                                    mainAxisAlignment:
                                        MainAxisAlignment.spaceBetween,
                                    children: [
                                      const Text(
                                        'Determinate progress (linked to Output volume)',
                                        style: kLabelSemiboldStyle,
                                      ),
                                      Text(
                                        '$sliderVolume%',
                                        style: kLabelSemiboldStyle,
                                      ),
                                    ],
                                  ),
                                  LinearProgressIndicator(
                                    value: sliderVolume / 100,
                                  ),
                                ],
                              ),
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 6,
                                children: [
                                  Row(
                                    mainAxisAlignment:
                                        MainAxisAlignment.spaceBetween,
                                    children: [
                                      const Text(
                                        'Indeterminate progress (background sync in flight)',
                                        style: kLabelSemiboldStyle,
                                      ),
                                      Text(
                                        'In flight...',
                                        style: theme.textTheme.bodySmall,
                                      ),
                                    ],
                                  ),
                                  const LinearProgressIndicator(),
                                ],
                              ),
                              const Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                children: [
                                  Text(
                                    'Spinner (<ActivityIndicator>)',
                                    style: kLabelSemiboldStyle,
                                  ),
                                  SizedBox.square(
                                    dimension: 20,
                                    child: CircularProgressIndicator(
                                      strokeWidth: 2,
                                    ),
                                  ),
                                ],
                              ),
                            ],
                          ),
                          const Divider(),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 12,
                            children: [
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 2,
                                children: [
                                  const Text(
                                    'Threshold gauges (<meter>)',
                                    style: kLabelBoldStyle,
                                  ),
                                  Text(
                                    'Measures a scalar value against low (50%), high (80%), and optimum (20%) bounds, automatically coloring the bar by threshold zone.',
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              const Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 6,
                                children: [
                                  Row(
                                    mainAxisAlignment:
                                        MainAxisAlignment.spaceBetween,
                                    children: [
                                      Text(
                                        'CPU load (Optimal zone)',
                                        style: kLabelSemiboldStyle,
                                      ),
                                      Text('32%', style: kLabelSemiboldStyle),
                                    ],
                                  ),
                                  SizedBox(
                                    width: double.infinity,
                                    child: SfLinearGauge(
                                      minimum: 0,
                                      maximum: 100,
                                      showLabels: false,
                                      showTicks: false,
                                      ranges: [
                                        LinearGaugeRange(
                                          startValue: 0,
                                          endValue: 50,
                                          color: Color(0xFF16A34A),
                                        ),
                                        LinearGaugeRange(
                                          startValue: 50,
                                          endValue: 80,
                                          color: Color(0xFFF59E0B),
                                        ),
                                        LinearGaugeRange(
                                          startValue: 80,
                                          endValue: 100,
                                          color: Color(0xFFDC2626),
                                        ),
                                      ],
                                      barPointers: [
                                        LinearBarPointer(value: 32),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                              const Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 6,
                                children: [
                                  Row(
                                    mainAxisAlignment:
                                        MainAxisAlignment.spaceBetween,
                                    children: [
                                      Text(
                                        'Memory pressure (Suboptimal warning zone)',
                                        style: kLabelSemiboldStyle,
                                      ),
                                      Text('68%', style: kLabelSemiboldStyle),
                                    ],
                                  ),
                                  SizedBox(
                                    width: double.infinity,
                                    child: SfLinearGauge(
                                      minimum: 0,
                                      maximum: 100,
                                      showLabels: false,
                                      showTicks: false,
                                      ranges: [
                                        LinearGaugeRange(
                                          startValue: 0,
                                          endValue: 50,
                                          color: Color(0xFF16A34A),
                                        ),
                                        LinearGaugeRange(
                                          startValue: 50,
                                          endValue: 80,
                                          color: Color(0xFFF59E0B),
                                        ),
                                        LinearGaugeRange(
                                          startValue: 80,
                                          endValue: 100,
                                          color: Color(0xFFDC2626),
                                        ),
                                      ],
                                      barPointers: [
                                        LinearBarPointer(value: 68),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                              const Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 6,
                                children: [
                                  Row(
                                    mainAxisAlignment:
                                        MainAxisAlignment.spaceBetween,
                                    children: [
                                      Text(
                                        'Disk usage (Critical breached zone)',
                                        style: kLabelSemiboldStyle,
                                      ),
                                      Text('94%', style: kLabelSemiboldStyle),
                                    ],
                                  ),
                                  SizedBox(
                                    width: double.infinity,
                                    child: SfLinearGauge(
                                      minimum: 0,
                                      maximum: 100,
                                      showLabels: false,
                                      showTicks: false,
                                      ranges: [
                                        LinearGaugeRange(
                                          startValue: 0,
                                          endValue: 50,
                                          color: Color(0xFF16A34A),
                                        ),
                                        LinearGaugeRange(
                                          startValue: 50,
                                          endValue: 80,
                                          color: Color(0xFFF59E0B),
                                        ),
                                        LinearGaugeRange(
                                          startValue: 80,
                                          endValue: 100,
                                          color: Color(0xFFDC2626),
                                        ),
                                      ],
                                      barPointers: [
                                        LinearBarPointer(value: 94),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Disclosure and modal side sheet',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 16,
                        children: [
                          Container(
                            margin: const EdgeInsets.symmetric(vertical: 8),
                            clipBehavior: Clip.hardEdge,
                            decoration: BoxDecoration(
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                              borderRadius: kSubtleBorderRadius,
                            ),
                            child: ExpansionTile(
                              initiallyExpanded: true,
                              title: const Text(
                                'Cluster deployment configuration details',
                                style: kLabelBoldStyle,
                              ),
                              children: [
                                Padding(
                                  padding: const EdgeInsets.only(top: 8),
                                  child: Text(
                                    'Worker replicas configured across 3 availability zones with automated health probing and failover routing.',
                                    style: theme.textTheme.bodyMedium?.copyWith(
                                      color: theme.colorScheme.onSurfaceVariant,
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ),
                          const Divider(),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 8,
                            children: [
                              const Text(
                                'Contextual side sheet (<Drawer direction="right">)',
                                style: kLabelBoldStyle,
                              ),
                              Text(
                                'Trailing-edge modal sheet for contextual inspectors, filters, and secondary details with backdrop dismissal.',
                                style: theme.textTheme.bodySmall,
                              ),
                              OutlinedButton(
                                onPressed: () =>
                                    _scaffoldKey.currentState!.openEndDrawer(),
                                child: const Text('Open inspector sheet'),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Tabular data and responsive tables',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Semantics(
                            header: true,
                            child: const Padding(
                              padding: EdgeInsets.all(8),
                              child: Text(
                                'Regional Infrastructure Performance',
                                style: TextStyle(fontWeight: FontWeight.w700),
                              ),
                            ),
                          ),
                          SizedBox(
                            width: double.infinity,
                            child: TableView.list(
                              pinnedRowCount: 1,
                              columnBuilder: (index) => TableSpan(
                                extent: FractionalTableSpanExtent(
                                  const [0.30, 0.25, 0.25, 0.20][index],
                                ),
                              ),
                              rowBuilder: (index) => index == 4
                                  ? const TableSpan(
                                      extent: FixedTableSpanExtent(40),
                                      foregroundDecoration: TableSpanDecoration(
                                        border: TableSpanBorder(
                                          leading: BorderSide(width: 2),
                                        ),
                                      ),
                                    )
                                  : const TableSpan(
                                      extent: FixedTableSpanExtent(40),
                                    ),
                              cells: [
                                [
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('Region'),
                                    ),
                                  ),
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('Uptime'),
                                    ),
                                  ),
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('Latency'),
                                    ),
                                  ),
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('Status'),
                                    ),
                                  ),
                                ],
                                [
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('us-central1'),
                                    ),
                                  ),
                                  TableViewCell(child: Text('99.99%')),
                                  TableViewCell(child: Text('12ms')),
                                  TableViewCell(child: Text('Active')),
                                ],
                                [
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('europe-west1'),
                                    ),
                                  ),
                                  TableViewCell(child: Text('99.95%')),
                                  TableViewCell(child: Text('24ms')),
                                  TableViewCell(child: Text('Active')),
                                ],
                                [
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('asia-east1'),
                                    ),
                                  ),
                                  TableViewCell(child: Text('99.98%')),
                                  TableViewCell(child: Text('48ms')),
                                  TableViewCell(child: Text('Active')),
                                ],
                                [
                                  TableViewCell(
                                    child: Semantics(
                                      header: true,
                                      child: Text('Global Average'),
                                    ),
                                  ),
                                  TableViewCell(
                                    columnMergeStart: 1,
                                    columnMergeSpan: 2,
                                    child: Text('99.97% (28ms avg)'),
                                  ),
                                  TableViewCell(
                                    columnMergeStart: 1,
                                    columnMergeSpan: 2,
                                    child: Text('99.97% (28ms avg)'),
                                  ),
                                  TableViewCell(child: Text('Healthy')),
                                ],
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
