import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

type AuthResponse = {
  token: string;
  user: {
    id: string;
    username: string;
    display_name: string;
    role: 'admin' | 'user';
    created_at: string;
    updated_at: string;
  };
};

async function loginAdmin(request: APIRequestContext) {
  const response = await request.post('/api/auth/login', {
    data: { username: 'suite-admin', password: 'Admin_1234' },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as AuthResponse;
}

async function createGathering(request: APIRequestContext, token: string) {
  const response = await request.post('/api/gatherings', {
    headers: { Authorization: `Bearer ${token}` },
    data: {
      title: `Query states ${Date.now()}`,
      description: 'Dependent query error-state coverage',
      host_name: 'Query State Host',
      expires_at: '2099-07-14T12:00:00Z',
    },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()).gathering as {
    id: string;
    invite_code: string;
  };
}

async function setAuth(page: Page, auth: AuthResponse) {
  await page.addInitScript(({ token, user }) => {
    window.localStorage.setItem('letsorder:auth_token', token);
    window.localStorage.setItem('letsorder:auth_user', JSON.stringify(user));
  }, auth);
}

test('join-page failures do not render the empty state and can be retried', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  await setAuth(page, admin);
  let attempts = 0;
  await page.route('**/api/gatherings/active', async (route) => {
    attempts += 1;
    await route.fulfill({ status: 500, json: { error: 'injected failure' } });
  });

  await page.goto('/join');
  await expect(page.getByText('Could not load active gatherings.')).toBeVisible();
  await expect(
    page.getByText('No active gatherings are open right now.'),
  ).not.toBeVisible();

  await page.getByRole('button', { name: 'Retry active gatherings' }).click();
  await expect.poll(() => attempts).toBeGreaterThan(1);
});

test('review dependent failures remain distinct from empty menu and photo states', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const lockResponse = await request.post(
    `/api/gatherings/${gathering.id}/lock`,
    { headers: { Authorization: `Bearer ${admin.token}` } },
  );
  expect(lockResponse.ok()).toBeTruthy();
  await setAuth(page, admin);

  await page.route(
    `**/api/gatherings/${gathering.id}/menu-items`,
    (route) => route.fulfill({ status: 403, json: { error: 'forbidden' } }),
  );
  await page.route(
    `**/api/gatherings/${gathering.id}/menu-ratings`,
    (route) => route.fulfill({ status: 500, json: { error: 'failed' } }),
  );
  await page.route(`**/api/gatherings/${gathering.id}/photos`, (route) =>
    route.abort('failed'),
  );

  await page.goto(`/review/${gathering.invite_code}`);
  await expect(page.getByText('Could not load the final menu.')).toBeVisible();
  await expect(page.getByText('Could not load dish ratings.')).toBeVisible();
  await expect(page.getByText('Could not load photos.')).toBeVisible();
  await expect(page.getByText('No final menu items yet.')).not.toBeVisible();
  await expect(
    page.getByText('Are you ready to take notes of the photos?'),
  ).not.toBeVisible();
  await expect(page.getByRole('button', { name: 'Retry final menu' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Retry ratings' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Retry photos' })).toBeVisible();
});

test('host dependent failures do not masquerade as empty history', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  await setAuth(page, admin);

  await page.route(
    `**/api/gatherings/${gathering.id}/participants`,
    (route) => route.fulfill({ status: 403, json: { error: 'forbidden' } }),
  );
  await page.route(
    `**/api/gatherings/${gathering.id}/activity-logs`,
    (route) => route.fulfill({ status: 500, json: { error: 'failed' } }),
  );

  await page.goto(`/host/${gathering.invite_code}`);
  await expect(page.getByText('Could not load participants.')).toBeVisible();
  await expect(page.getByText('Could not load recent activity.')).toBeVisible();
  await expect(page.getByText('No participants yet.')).not.toBeVisible();
  await expect(page.getByText('No activity yet.')).not.toBeVisible();
  await expect(page.getByRole('button', { name: 'Retry participants' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Retry activity' })).toBeVisible();
});
