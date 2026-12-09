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

import 'dart:convert';
import 'dart:ui';

import 'package:aether_flutter/aether_annotations.dart';
import 'package:aether_flutter/localization.dart';
import 'package:flutter/material.dart';
import 'package:flutter_gen/gen_l10n/app_localizations.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:intl/intl.dart' hide TextDirection;
import 'package:styled_text/styled_text.dart';

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 17: Internationalization',
  description: 'Translated messages, plural and ordinal rules, locale-aware number and date formatting, right-to-left layout and localized validation messages.',
)
class InternationalizationDemoScreen extends StatefulWidget {
  const InternationalizationDemoScreen({super.key});

  @override
  State<InternationalizationDemoScreen> createState() =>
      _InternationalizationDemoScreenState();
}

class _InternationalizationDemoScreenState
    extends State<InternationalizationDemoScreen> {
  int count = 1;
  int place = 1;
  String gender = 'other';
  String displayName = '';
  final _formKey = GlobalKey<FormState>();

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final mixedSample = l10n.i18nDemoRtlMixedSample;

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          TutorialHeader(
            prevPath: '16_entities',
            nextPath: '00_overview_hub',
            homeLabel: l10n.i18nDemoNavHome,
            prevLabel: l10n.i18nDemoNavPrev,
            nextLabel: l10n.i18nDemoNavNext,
          ),
          Expanded(
            child: SingleChildScrollView(
              child: TutorialColumn(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 16,
                  children: [
                    TutorialCard(
                      padding: const EdgeInsets.all(20),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            l10n.i18nDemoTitle,
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            l10n.i18nDemoIntro,
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: const ValueKey('i18n-language'),
                      width: double.infinity,
                      padding: const EdgeInsets.all(20),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surface,
                        borderRadius: kCardBorderRadius,
                        border: Border.all(
                          color: theme.colorScheme.outlineVariant,
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            l10n.i18nDemoLanguageHeading,
                            style: kCardTitleStyle,
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    context.setLocale(const Locale('en')),
                                child: Text(
                                  'English',
                                  locale: const Locale('en'),
                                ),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    context.setLocale(const Locale('es')),
                                child: Text(
                                  'Español',
                                  locale: const Locale('es'),
                                ),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    context.setLocale(const Locale('ar')),
                                child: Text(
                                  'العربية',
                                  locale: const Locale('ar'),
                                ),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    context.setLocale(const Locale('ja')),
                                child: Text('日本語', locale: const Locale('ja')),
                              ),
                              TextButton(
                                style: TextButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => context.resetLocale(),
                                child: Text(l10n.i18nDemoLanguageDeviceDefault),
                              ),
                            ],
                          ),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 4,
                            children: [
                              Text(
                                l10n.i18nDemoLanguageActive(
                                  Localizations.localeOf(context).languageCode,
                                ),
                                style: theme.textTheme.bodySmall,
                              ),
                              Text(
                                l10n.i18nDemoLanguageDeviceLocale(
                                  PlatformDispatcher.instance.locale
                                      .toLanguageTag(),
                                ),
                                style: theme.textTheme.bodySmall,
                              ),
                              Text(
                                l10n.i18nDemoLanguageDirection(
                                  Directionality.of(context).name,
                                ),
                                style: theme.textTheme.bodySmall,
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: const ValueKey('i18n-plural'),
                      width: double.infinity,
                      padding: const EdgeInsets.all(20),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surface,
                        borderRadius: kCardBorderRadius,
                        border: Border.all(
                          color: theme.colorScheme.outlineVariant,
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            l10n.i18nDemoPluralHeading,
                            style: kCardTitleStyle,
                          ),
                          Text(
                            l10n.i18nDemoPluralBody,
                            style: theme.textTheme.bodySmall,
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            crossAxisAlignment: WrapCrossAlignment.center,
                            children: [
                              Semantics(
                                label: l10n.i18nDemoPluralDecrement,
                                child: FilledButton.tonal(
                                  style: FilledButton.styleFrom(
                                    visualDensity: VisualDensity.compact,
                                  ),
                                  onPressed: () => setState(
                                    () => count = count > 0 ? count - 1 : 0,
                                  ),
                                  child: const Text('−'),
                                ),
                              ),
                              ConstrainedBox(
                                constraints: const BoxConstraints(
                                  minWidth: 220,
                                ),
                                child: Text(
                                  l10n.i18nDemoPluralItems(count),
                                  key: const ValueKey('i18n-plural-value'),
                                  style: theme.textTheme.bodyMedium,
                                ),
                              ),
                              Semantics(
                                label: l10n.i18nDemoPluralIncrement,
                                child: FilledButton.tonal(
                                  style: FilledButton.styleFrom(
                                    visualDensity: VisualDensity.compact,
                                  ),
                                  onPressed: () => setState(
                                    () => count = count < 12 ? count + 1 : 12,
                                  ),
                                  child: const Text('+'),
                                ),
                              ),
                              TextButton(
                                style: TextButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => setState(() => count = 100),
                                child: Text(l10n.i18nDemoPluralHundred),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: const ValueKey('i18n-ordinal'),
                      width: double.infinity,
                      padding: const EdgeInsets.all(20),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surface,
                        borderRadius: kCardBorderRadius,
                        border: Border.all(
                          color: theme.colorScheme.outlineVariant,
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            l10n.i18nDemoOrdinalHeading,
                            style: kCardTitleStyle,
                          ),
                          Row(
                            spacing: 8,
                            crossAxisAlignment: CrossAxisAlignment.center,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => setState(
                                  () => place = place >= 24 ? 1 : place + 1,
                                ),
                                child: const Text('+1'),
                              ),
                              Text(
                                l10n.i18nDemoOrdinalPlace(place),
                                style: theme.textTheme.bodyMedium,
                              ),
                            ],
                          ),
                          Text(
                            l10n.i18nDemoContextHeading,
                            style: kCardTitleStyle,
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    setState(() => gender = 'male'),
                                child: Text(l10n.i18nDemoContextMale),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    setState(() => gender = 'female'),
                                child: Text(l10n.i18nDemoContextFemale),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    setState(() => gender = 'other'),
                                child: Text(l10n.i18nDemoContextOther),
                              ),
                            ],
                          ),
                          Text(
                            l10n.i18nDemoContextInvite(gender),
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: const ValueKey('i18n-format'),
                      width: double.infinity,
                      padding: const EdgeInsets.all(20),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surface,
                        borderRadius: kCardBorderRadius,
                        border: Border.all(
                          color: theme.colorScheme.outlineVariant,
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            l10n.i18nDemoFormatHeading,
                            style: kCardTitleStyle,
                          ),
                          Text(
                            l10n.i18nDemoFormatBody(
                              PlatformDispatcher.instance.locale
                                  .toLanguageTag(),
                            ),
                            style: theme.textTheme.bodySmall,
                          ),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 4,
                            children: [
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatDecimal,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    NumberFormat.decimalPattern().format(
                                      1234567.891,
                                    ),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatCurrency,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    NumberFormat.simpleCurrency(name: 'EUR')
                                        .format(1234.5),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatMerchant,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    NumberFormat.simpleCurrency(name: 'JPY')
                                        .format(1234.5),
                                    locale: const Locale('ja', 'JP'),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatPercent,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    NumberFormat.percentPattern().format(0.256),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatCompact,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    NumberFormat.compact().format(1234567),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatDate,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    DateFormat.yMMMMd().format(
                                      DateTime.fromMillisecondsSinceEpoch(
                                        1767225600000,
                                      ),
                                    ),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatRelative,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    RelativeTimeFormat(
                                      null,
                                      RelativeTimeNumeric.auto,
                                    ).format(-1, RelativeTimeUnit.day),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                spacing: 8,
                                children: [
                                  Text(
                                    l10n.i18nDemoFormatList,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                  Text(
                                    ListFormat().format([
                                      'Ada',
                                      'Grace',
                                      'Linus',
                                    ]),
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                              Text(
                                l10n.i18nDemoFormatDue(3),
                                style: theme.textTheme.bodySmall,
                              ),
                              Text(
                                l10n.i18nDemoFormatBasket(
                                  jsonEncode(['tea', 'milk', 'bread']),
                                ),
                                style: theme.textTheme.bodySmall,
                              ),
                              Text(
                                l10n.i18nDemoFormatNested,
                                style: theme.textTheme.bodySmall,
                              ),
                              StyledText(
                                text: l10n.i18nDemoFormatRich,
                                style: theme.textTheme.bodySmall,
                                tags: {
                                  'b': StyledTextTag(
                                    style: const TextStyle(
                                      fontWeight: FontWeight.bold,
                                    ),
                                  ),
                                  'link': StyledTextActionTag(
                                    (_, __) =>
                                        Navigator.of(context)
                                            .pushNamed('/docs/i18n'),
                                  ),
                                },
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: const ValueKey('i18n-rtl'),
                      width: double.infinity,
                      padding: const EdgeInsets.all(20),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surface,
                        borderRadius: kCardBorderRadius,
                        border: Border.all(
                          color: theme.colorScheme.outlineVariant,
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(l10n.i18nDemoRtlHeading, style: kCardTitleStyle),
                          Text(
                            l10n.i18nDemoRtlBody,
                            style: theme.textTheme.bodySmall,
                          ),
                          Container(
                            padding: const EdgeInsetsDirectional.only(
                              start: 16,
                            ),
                            decoration: BoxDecoration(
                              border: BorderDirectional(
                                start: BorderSide(
                                  color: theme.colorScheme.primary,
                                  width: 4,
                                ),
                              ),
                            ),
                            child: Row(
                              spacing: 12,
                              crossAxisAlignment: CrossAxisAlignment.center,
                              children: [
                                SvgPicture.network(
                                  '/images/aetherux_icon_black.svg',
                                  semanticsLabel: l10n.i18nDemoRtlLogoAlt,
                                  width: 24,
                                  height: 24,
                                ),
                                Text(
                                  l10n.i18nDemoRtlNext,
                                  style: theme.textTheme.bodyMedium,
                                ),
                                Semantics(
                                  excludeSemantics: true,
                                  child: Transform.flip(
                                    flipX:
                                        Directionality.of(context) ==
                                        TextDirection.rtl,
                                    child: const Text(
                                      '→',
                                      key: ValueKey('i18n-rtl-arrow'),
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 4,
                            children: [
                              Text(
                                l10n.i18nDemoRtlMixedLabel,
                                style: theme.textTheme.bodySmall,
                              ),
                              Container(
                                key: const ValueKey('i18n-rtl-mixed'),
                                padding: const EdgeInsets.all(8),
                                decoration: BoxDecoration(
                                  borderRadius: kSubtleBorderRadius,
                                  border: Border.all(
                                    color: theme.colorScheme.outlineVariant,
                                  ),
                                ),
                                child: Text(
                                  mixedSample,
                                  textDirection:
                                      Bidi.detectRtlDirectionality(mixedSample)
                                      ? TextDirection.rtl
                                      : TextDirection.ltr,
                                  style: theme.textTheme.bodyMedium,
                                ),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: const ValueKey('i18n-form'),
                      width: double.infinity,
                      padding: const EdgeInsets.all(20),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surface,
                        borderRadius: kCardBorderRadius,
                        border: Border.all(
                          color: theme.colorScheme.outlineVariant,
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            l10n.i18nDemoFormHeading,
                            style: kCardTitleStyle,
                          ),
                          Text(
                            l10n.i18nDemoFormBody,
                            style: theme.textTheme.bodySmall,
                          ),
                          Form(
                            key: _formKey,
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              spacing: 8,
                              children: [
                                Text(
                                  l10n.i18nDemoFormNameLabel,
                                  style: theme.textTheme.bodySmall,
                                ),
                                Row(
                                  spacing: 8,
                                  crossAxisAlignment: CrossAxisAlignment.center,
                                  children: [
                                    Expanded(
                                      child: TextFormField(
                                        key: const ValueKey(
                                          'i18n-display-name',
                                        ),
                                        initialValue: displayName,
                                        decoration: InputDecoration(
                                          hintText:
                                              l10n.i18nDemoFormNamePlaceholder,
                                        ),
                                        validator: (val) =>
                                            (val == null ||
                                                val.isEmpty ||
                                                val.length < 2)
                                            ? 'Invalid'
                                            : null,
                                        onChanged: (val) =>
                                            setState(() => displayName = val),
                                      ),
                                    ),
                                    ElevatedButton(
                                      onPressed: () {
                                        _formKey.currentState!.validate();
                                      },
                                      child: Text(l10n.i18nDemoFormSubmit),
                                    ),
                                  ],
                                ),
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
