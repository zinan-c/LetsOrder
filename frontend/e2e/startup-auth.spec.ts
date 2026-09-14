import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

type User = {
  id: string;
  username: string;
  display_name: string;
  role: 'admin' | 'user';
  created_at: string;
  updated_at: string;
};

type AuthResponse = {
  token: string;
  user: User;
};

async function loginAdmin(request: APIRequestContext) {
  const response = await request.post('/api/auth/login', {
    data: { username: 'suite-admin', password: 'Admin_1234' },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as AuthResponse;
}

async function setAuth(page: Page, auth: AuthResponse) {
  await page.addInitScript(({ token, user }) => {
    window.localStorage.setItem('letsorder:auth_token', token);
    window.localStorage.setItem('letsorder:auth_user', JSON.stringify(user));
  }, auth);
}

test('clears a stored session after a definitive /me authentication failure', async ({
  page,
  request,
}) => {
  const auth = await loginAdmin(request);
  await page.route('**/api/auth/me', (route) =>
    route.fulfill({
      status: 401,
      contentType: 'application/json',
      body: JSON.stringify({ error: 'authentication is required' }),
    }),
  );

  await setAuth(page, auth);
  await page.goto('/join');

  await expect(page.getByRole('heading', { name: 'Log in to LetsOrder' })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('letsorder:auth_token')))
    .toBeNull();
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('letsorder:auth_user')))
    .toBeNull();
});

test('preserves a stored session and offers retry after a server failure', async ({
  page,
  request,
}) => {
  const auth = await loginAdmin(request);
  await page.route('**/api/auth/me', (route) =>
    route.fulfill({
      status: 500,
      contentType: 'application/json',
      body: JSON.stringify({ error: 'temporary failure' }),
    }),
  );

  await setAuth(page, auth);
  await page.goto('/join');

  await expect(page.getByRole('alert')).toContainText('Your saved login is still here');
  await expect(page.getByRole('button', { name: 'Retry' })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('letsorder:auth_token')))
    .toBe(auth.token);
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('letsorder:auth_user')))
    .toContain(auth.user.username);
});

test('preserves a stored session after an offline /me request', async ({ page, request }) => {
  const auth = await loginAdmin(request);
  await page.route('**/api/auth/me', (route) => route.abort('failed'));

  await setAuth(page, auth);
  await page.goto('/join');

  await expect(page.getByRole('alert')).toContainText('Your saved login is still here');
  await expect(page.getByRole('button', { name: 'Retry' })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => localStorage.getItem('letsorder:auth_token')))
    .toBe(auth.token);
});
