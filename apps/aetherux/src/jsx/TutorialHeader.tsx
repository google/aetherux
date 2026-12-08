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


interface HeaderProps {
  prevPath?: string;
  prevLabel?: string;
  nextPath?: string;
  nextLabel?: string;
  homePath?: string;
  homeLabel?: string;
}

export default function TutorialHeader({
  prevPath,
  prevLabel = '◀ Previous',
  nextPath,
  nextLabel = 'Next ▶',
  homePath = '00_overview_hub',
  homeLabel = '🏠 Tutorial',
}: HeaderProps) {
  const router = useRouter();

  return (
    <VStack
      className="tutorial-header-container"
      component_name="TutorialHeader"
      style={{width: '100%'}}>
      {/* The bar spans the screen; its contents line up with the page column. */}
      <HStack
        className="tutorial-header-row tutorial-column"
        style={{
          alignItems: 'center',
          justifyContent: 'space-between',
        }}>
        {/* Tutorial Overview Hub button */}
        <Button
          variant="ghost"
          size="sm"
          className="tutorial-nav-pill"
          style={{fontSize: 'var(--text-xs)', fontWeight: 600}}
          onClick={() => router.push(homePath, {prefetch: 'hover', transition: 'fade'})}>
          {homeLabel}
        </Button>

        {/* Prev / Next action pill group */}
        <HStack style={{alignItems: 'center', gap: 8}}>
          {prevPath ? (
            <Button
              variant="ghost"
              size="sm"
              className="tutorial-nav-pill"
              style={{fontSize: 'var(--text-xs)', fontWeight: 600}}
              onClick={() => router.push(prevPath, {prefetch: 'hover', transition: 'slide-right'})}>
              {prevLabel}
            </Button>
          ) : null}
          {nextPath ? (
            <Button
              variant="ghost"
              size="sm"
              className="tutorial-nav-pill"
              style={{fontSize: 'var(--text-xs)', fontWeight: 600}}
              onClick={() => router.push(nextPath, {prefetch: 'eager', transition: 'slide-left'})}>
              {nextLabel}
            </Button>
          ) : null}
        </HStack>
      </HStack>
    </VStack>
  );
}
