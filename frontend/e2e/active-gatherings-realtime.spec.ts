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

type Gathering = {
  id: string;
  invite_code: string;
  title: string;
};

async function loginAdmin(request: APIRequestContext) {
  const response = await request.post('/api/auth/login', {
    data: { username: 'suite-admin', password: 'Admin_1234' },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as AuthResponse;
}

async function registerViewer(request: APIRequestContext) {
  const response = await request.post('/api/auth/register', {
    data: { display_name: `Active List Viewer ${Date.now()}` },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as AuthResponse;
}

async function createGathering(
  request: APIRequestContext,
  adminToken: string,
  title: string,
  expiresAt: string,
) {
  const response = await request.post('/api/gatherings', {
    headers: { Authorization: `Bearer ${adminToken}` },
    data: {
      title,
      description: 'Active gathering realtime coverage',
      host_name: 'Active List Host',
      expires_at: expiresAt,
    },
  });
  expect(response.ok()).toBeTruthy();
  const body = await response.json();
  return body.gathering as Gathering;
}

async function setAuth(page: Page, auth: AuthResponse) {
  await page.addInitScript(({ token, user }) => {
    window.localStorage.setItem('letsorder:auth_token', token);
    window.localStorage.setItem('letsorder:auth_user', JSON.stringify(user));
  }, auth);
}

function gatheringCard(page: Page, title: string) {
  return page.locator('.join-gathering-card').filter({ hasText: title });
}

test('active gathering list refreshes for create, lock, expiry, and archive', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const viewer = await registerViewer(request);
  await setAuth(page, viewer);

  const activeListResponse = page.waitForResponse(
    (response) =>
      response.request().method() === 'GET' &&
      response.url().endsWith('/api/gatherings/active') &&
      response.ok(),
  );
  const applicationSocket = page.waitForEvent('websocket', {
    predicate: (socket) => new URL(socket.url()).pathname === '/api/ws',
  });
  await page.goto('/join');
  await Promise.all([activeListResponse, applicationSocket]);
  await expect(
    page.getByRole('heading', { name: 'Join an active gathering' }),
  ).toBeVisible();

  const lockTitle = `Realtime lock ${Date.now()}`;
  const lockGathering = await createGathering(
    request,
    admin.token,
    lockTitle,
    '2099-08-01T12:00:00Z',
  );
  const lockCard = gatheringCard(page, lockTitle);
  await expect(lockCard).toHaveCount(1);

  const lockResponse = await request.post(
    `/api/gatherings/${lockGathering.id}/lock`,
    { headers: { Authorization: `Bearer ${admin.token}` } },
  );
  expect(lockResponse.ok()).toBeTruthy();
  await expect(lockCard).toHaveCount(0);

  const expiryTitle = `Realtime expiry ${Date.now()}`;
  const expiryGathering = await createGathering(
    request,
    admin.token,
    expiryTitle,
    new Date(Date.now() + 3_000).toISOString(),
  );
  const expiryCard = gatheringCard(page, expiryTitle);
  await expect(expiryCard).toHaveCount(1);
  await page.waitForTimeout(3_500);

  const expiryResponse = await request.get(
    `/api/gatherings/${expiryGathering.invite_code}`,
    { headers: { Authorization: `Bearer ${admin.token}` } },
  );
  expect(expiryResponse.ok()).toBeTruthy();
  expect((await expiryResponse.json()).gathering.status).toBe('locked');
  await expect(expiryCard).toHaveCount(0);

  const archiveTitle = `Realtime archive ${Date.now()}`;
  const archiveGathering = await createGathering(
    request,
    admin.token,
    archiveTitle,
    '2099-08-01T12:00:00Z',
  );
  const archiveCard = gatheringCard(page, archiveTitle);
  await expect(archiveCard).toHaveCount(1);

  const archiveResponse = await request.delete(
    `/api/gatherings/${archiveGathering.id}`,
    { headers: { Authorization: `Bearer ${admin.token}` } },
  );
  expect(archiveResponse.ok()).toBeTruthy();
  await expect(archiveCard).toHaveCount(0);
});
