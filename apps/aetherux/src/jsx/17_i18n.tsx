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

import TutorialHeader from './TutorialHeader';

export const metadata = {
  title: 'Lesson 17: Internationalization',
  description:
    'Translated messages, plural and ordinal rules, locale-aware number and date formatting, right-to-left layout and localized validation messages.',
};

/**
 * JSX-only showcase for Aether's i18n support. Every user-visible string is a
 * catalog key in apps/aetherux/locales/<language>.json; language names are
 * endonyms and stay untranslated.
 */
export default function InternationalizationDemo() {
  const {t, i18n} = useTranslation();
  const [count, setCount] = useState(1);
  const [place, setPlace] = useState(1);
  const [gender, setGender] = useState('other');
  const [displayName, setDisplayName] = useState('');

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="16_entities"
          nextPath="00_overview_hub"
          homeLabel={t('i18n_demo.nav_home')}
          prevLabel={t('i18n_demo.nav_prev')}
          nextLabel={t('i18n_demo.nav_next')}
        />
        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack className="tutorial-column" style={{padding: 16, gap: 16}}>
            {/* Lesson intro */}
            <VStack className="tutorial-card-surface" style={{gap: 8}}>
              <h1 className="tutorial-title-large">{t('i18n_demo.title')}</h1>
              <p className="tutorial-body-medium">{t('i18n_demo.intro')}</p>
            </VStack>

            {/* 1. Language switcher */}
            <VStack
              id="i18n-language"
              className="tutorial-card-surface"
              style={{gap: 12}}>
              <h3>{t('i18n_demo.language.heading')}</h3>
              <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  lang="en"
                  onClick={() => i18n.changeLanguage('en')}>
                  English
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  lang="es"
                  onClick={() => i18n.changeLanguage('es')}>
                  Español
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  lang="ar"
                  onClick={() => i18n.changeLanguage('ar')}>
                  العربية
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  lang="ja"
                  onClick={() => i18n.changeLanguage('ja')}>
                  日本語
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => i18n.changeLanguage()}>
                  {t('i18n_demo.language.deviceDefault')}
                </Button>
              </HStack>
              <VStack style={{gap: 4}}>
                <span className="tutorial-body-small">
                  {t('i18n_demo.language.active', {language: i18n.language})}
                </span>
                <span className="tutorial-body-small">
                  {t('i18n_demo.language.deviceLocale', {
                    tag: navigator.language,
                  })}
                </span>
                <span className="tutorial-body-small">
                  {t('i18n_demo.language.direction', {dir: i18n.dir()})}
                </span>
              </VStack>
            </VStack>

            {/* 2. Cardinal plurals */}
            <VStack
              id="i18n-plural"
              className="tutorial-card-surface"
              style={{gap: 12}}>
              <h3>{t('i18n_demo.plural.heading')}</h3>
              <p className="tutorial-body-small">
                {t('i18n_demo.plural.body')}
              </p>
              <HStack style={{gap: 8, alignItems: 'center', flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  aria-label={t('i18n_demo.plural.decrement')}
                  onClick={() => setCount(count > 0 ? count - 1 : 0)}>
                  −
                </Button>
                <span
                  id="i18n-plural-value"
                  className="tutorial-body-medium"
                  style={{minWidth: 220}}>
                  {t('i18n_demo.plural.items', {count})}
                </span>
                <Button
                  variant="secondary"
                  size="sm"
                  aria-label={t('i18n_demo.plural.increment')}
                  onClick={() => setCount(count < 12 ? count + 1 : 12)}>
                  +
                </Button>
                <Button variant="ghost" size="sm" onClick={() => setCount(100)}>
                  {t('i18n_demo.plural.hundred')}
                </Button>
              </HStack>
            </VStack>

            {/* 3. Ordinals and context */}
            <VStack
              id="i18n-ordinal"
              className="tutorial-card-surface"
              style={{gap: 12}}>
              <h3>{t('i18n_demo.ordinal.heading')}</h3>
              <HStack style={{gap: 8, alignItems: 'center'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setPlace(place >= 24 ? 1 : place + 1)}>
                  +1
                </Button>
                <span className="tutorial-body-medium">
                  {t('i18n_demo.ordinal.place', {count: place, ordinal: true})}
                </span>
              </HStack>
              <h3>{t('i18n_demo.context.heading')}</h3>
              <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setGender('male')}>
                  {t('i18n_demo.context.male')}
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setGender('female')}>
                  {t('i18n_demo.context.female')}
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setGender('other')}>
                  {t('i18n_demo.context.other')}
                </Button>
              </HStack>
              <span className="tutorial-body-medium">
                {t('i18n_demo.context.invite', {context: gender})}
              </span>
            </VStack>

            {/* 4. Locale-aware formatting (device locale, not app language) */}
            <VStack
              id="i18n-format"
              className="tutorial-card-surface"
              style={{gap: 12}}>
              <h3>{t('i18n_demo.format.heading')}</h3>
              <p className="tutorial-body-small">
                {t('i18n_demo.format.body', {tag: navigator.language})}
              </p>
              <VStack style={{gap: 4}}>
                <HStack
                  style={{
                    gap: 8,
                    justifyContent: 'space-between',
                    flexWrap: 'wrap',
                  }}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.decimal')}
                  </span>
                  <span className="tutorial-body-small">
                    {formatNumber(1234567.891)}
                  </span>
                </HStack>
                <HStack style={{gap: 8, justifyContent: 'space-between'}}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.currency')}
                  </span>
                  <span className="tutorial-body-small">
                    {formatNumber(1234.5, 'currency:EUR')}
                  </span>
                </HStack>
                <HStack style={{gap: 8, justifyContent: 'space-between'}}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.merchant')}
                  </span>
                  {/* `lang` scopes formatting: always yen, in Japanese style. */}
                  <span lang="ja-JP" className="tutorial-body-small">
                    {formatNumber(1234.5, 'currency:JPY')}
                  </span>
                </HStack>
                <HStack style={{gap: 8, justifyContent: 'space-between'}}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.percent')}
                  </span>
                  <span className="tutorial-body-small">
                    {formatNumber(0.256, 'percent')}
                  </span>
                </HStack>
                <HStack style={{gap: 8, justifyContent: 'space-between'}}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.compact')}
                  </span>
                  <span className="tutorial-body-small">
                    {formatNumber(1234567, 'compact')}
                  </span>
                </HStack>
                <HStack style={{gap: 8, justifyContent: 'space-between'}}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.date')}
                  </span>
                  <span className="tutorial-body-small">
                    {/* 2026-01-01T00:00:00Z, fixed so goldens stay stable. */}
                    {formatDateTime(1767225600000, 'long')}
                  </span>
                </HStack>
                <HStack style={{gap: 8, justifyContent: 'space-between'}}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.relative')}
                  </span>
                  <span className="tutorial-body-small">
                    {formatRelativeTime(-1, 'day', {numeric: 'auto'})}
                  </span>
                </HStack>
                <HStack style={{gap: 8, justifyContent: 'space-between'}}>
                  <span className="tutorial-body-small">
                    {t('i18n_demo.format.list')}
                  </span>
                  <span className="tutorial-body-small">
                    {formatList(['Ada', 'Grace', 'Linus'])}
                  </span>
                </HStack>
                <p className="tutorial-body-small">
                  {t('i18n_demo.format.due', {days: 3})}
                </p>
                <p className="tutorial-body-small">
                  {t('i18n_demo.format.basket', {
                    items: '["tea","milk","bread"]',
                  })}
                </p>
                <p className="tutorial-body-small">
                  {t('i18n_demo.format.nested')}
                </p>
                <p className="tutorial-body-small">
                  <Trans
                    i18nKey="i18n_demo.format.rich"
                    components={{b: <b />, link: <a href="/docs/i18n" />}}
                  />
                </p>
              </VStack>
            </VStack>

            {/* 5. Right-to-left layout */}
            <VStack
              id="i18n-rtl"
              className="tutorial-card-surface"
              style={{gap: 12}}>
              <h3>{t('i18n_demo.rtl.heading')}</h3>
              <p className="tutorial-body-small">{t('i18n_demo.rtl.body')}</p>
              <HStack
                className="ps-4"
                style={{
                  gap: 12,
                  alignItems: 'center',
                  borderInlineStart: '4px solid var(--color-primary)',
                }}>
                <img
                  src="/images/aetherux_icon_black.svg"
                  alt={t('i18n_demo.rtl.logoAlt')}
                  style={{width: '24px', height: '24px', flexShrink: 0}}
                />
                <span className="tutorial-body-medium">
                  {t('i18n_demo.rtl.next')}
                </span>
                <span
                  id="i18n-rtl-arrow"
                  className="ms-2 rtl:-scale-x-100"
                  aria-hidden="true">
                  →
                </span>
              </HStack>
              <VStack style={{gap: 4}}>
                <span className="tutorial-body-small">
                  {t('i18n_demo.rtl.mixedLabel')}
                </span>
                <p
                  id="i18n-rtl-mixed"
                  dir="auto"
                  className="tutorial-body-medium"
                  style={{
                    padding: 8,
                    borderRadius: 8,
                    border: '1px solid var(--color-border)',
                  }}>
                  {t('i18n_demo.rtl.mixedSample')}
                </p>
              </VStack>
            </VStack>

            {/* 6. Localized framework validation messages */}
            <VStack
              id="i18n-form"
              className="tutorial-card-surface"
              style={{gap: 12}}>
              <h3>{t('i18n_demo.form.heading')}</h3>
              <p className="tutorial-body-small">{t('i18n_demo.form.body')}</p>
              <form
                onSubmit={(e: any) => {
                  e.preventDefault();
                }}>
                <VStack style={{gap: 8}}>
                  <label
                    htmlFor="i18n-display-name"
                    className="tutorial-body-small">
                    {t('i18n_demo.form.nameLabel')}
                  </label>
                  <HStack style={{gap: 8, alignItems: 'center'}}>
                    <input
                      id="i18n-display-name"
                      type="text"
                      placeholder={t('i18n_demo.form.namePlaceholder')}
                      value={displayName}
                      onChange={(e: any) => setDisplayName(e.target.value)}
                      required
                      minLength={2}
                      style={{flexGrow: 1}}
                    />
                    <Button type="submit" variant="primary">
                      {t('i18n_demo.form.submit')}
                    </Button>
                  </HStack>
                </VStack>
              </form>
            </VStack>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
