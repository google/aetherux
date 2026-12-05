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

// The sign-in screen, at `/login` by convention (set `auth.login_route` in
// aether_app_config.json to use another route). A protected route shows it,
// with status 401, to signed-out users; after signing in, the route they asked
// for loads in its place. It must stay in `sandbox.trusted_routes`: sign-in
// commands run only on trusted routes.

// `aether init` replaces the placeholder with your app's name.
const APP_NAME = '{{APP_NAME}}';

export default function Login() {
  const {status, account, signIn, signOut} = useAuth();
  const [message, setMessage] = useState('');

  return (
    <Box
      padding="32px"
      gap="24px"
      background="var(--color-background)"
      minHeight="100vh"
      alignItems="center"
      justifyContent="center">
      <Box
        background="var(--color-surface)"
        padding="28px"
        borderRadius="16px"
        border="1px solid var(--color-border)"
        gap="16px"
        maxWidth="420px"
        width="100%">
        <Text fontSize="24px" fontWeight="700" color="var(--color-text)">
          Sign in to {APP_NAME}
        </Text>

        {status === 'unknown' && (
          <Text fontSize="14px" color="var(--color-text-muted)">
            Checking your account…
          </Text>
        )}

        {status === 'signed_out' && (
          <Stack gap="12px">
            <Text fontSize="14px" color="var(--color-text-muted)">
              Sign in to continue.
            </Text>
            <Button
              onClick={() =>
                signIn()
                  .then(() => setMessage(''))
                  .catch((err) =>
                    setMessage(
                      err.error === 'cancelled'
                        ? 'Sign-in was cancelled.'
                        : 'Sign-in failed. Please try again.',
                    ),
                  )
              }
              background="var(--color-primary)"
              color="#FFFFFF"
              padding="10px 16px"
              borderRadius="8px">
              Sign in
            </Button>
          </Stack>
        )}

        {status === 'signed_in' && (
          <Stack gap="12px">
            <Text fontSize="14px" color="var(--color-text)">
              Signed in as {account.displayName}
            </Text>
            <Stack direction="row" gap="12px">
              <Button
                onClick={() => Aether.navigate('/index')}
                background="var(--color-primary)"
                color="#FFFFFF"
                padding="10px 16px"
                borderRadius="8px">
                Continue
              </Button>
              <Button
                onClick={() => signOut()}
                padding="10px 16px"
                borderRadius="8px">
                Sign out
              </Button>
            </Stack>
          </Stack>
        )}

        {message !== '' && (
          <Text fontSize="14px" color="var(--color-error, #d93025)">
            {message}
          </Text>
        )}
      </Box>
    </Box>
  );
}
