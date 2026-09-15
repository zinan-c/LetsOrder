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
  participant?: { id: string } | null;
};

type Gathering = {
  id: string;
  invite_code: string;
  title: string;
};

type CreatedGathering = {
  gathering: Gathering;
  access_token: string;
};

type MenuItem = {
  id: string;
  revision: number;
  name: string;
};

async function loginAdmin(request: APIRequestContext) {
  const response = await request.post('/api/auth/login', {
    data: { username: 'suite-admin', password: 'Admin_1234' },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as AuthResponse;
}

async function createGathering(request: APIRequestContext, adminToken: string) {
  const response = await request.post('/api/gatherings', {
    headers: { Authorization: `Bearer ${adminToken}` },
    data: {
      title: `E2E Conflict ${Date.now()}`,
      description: 'E2E gathering for browser conflict tests',
      host_name: 'E2E Host',
      expires_at: '2099-07-14T12:00:00Z',
    },
  });
  expect(response.ok()).toBeTruthy();
  const body = await response.json();
  return body.gathering as Gathering;
}

async function createGatheringWithHostClaim(
  request: APIRequestContext,
  adminToken: string,
) {
  const response = await request.post('/api/gatherings', {
    headers: { Authorization: `Bearer ${adminToken}` },
    data: {
      title: `E2E Host Claim ${Date.now()}`,
      description: 'E2E gathering for host claim tests',
      host_name: 'E2E Host Claimant',
      expires_at: '2099-07-14T12:00:00Z',
    },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as CreatedGathering;
}

async function registerUser(
  request: APIRequestContext,
  displayName: string,
  gatheringId: string,
) {
  const response = await request.post('/api/auth/register', {
    data: { display_name: displayName, gathering_id: gatheringId },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as AuthResponse;
}

async function createMenuItem(
  request: APIRequestContext,
  userToken: string,
  gatheringId: string,
  participantId: string,
) {
  const response = await request.post(`/api/gatherings/${gatheringId}/menu-items`, {
    headers: { Authorization: `Bearer ${userToken}` },
    data: {
      created_by: participantId,
      name: 'Conflict noodles',
      category: 'Main',
      quantity: 1,
      unit: 'plates',
      owner_name: 'E2E Chef',
      status: 'planned',
    },
  });
  expect(response.ok()).toBeTruthy();
  const body = await response.json();
  return body.menu_item as MenuItem;
}

async function setAuth(page: Page, auth: AuthResponse) {
  await page.addInitScript(({ token, user }) => {
    window.localStorage.setItem('letsorder:auth_token', token);
    window.localStorage.setItem('letsorder:auth_user', JSON.stringify(user));
  }, auth);
}

test('protected routes hide content when the user is not logged in', async ({ page }) => {
  await page.goto('/join');

  await expect(page.getByText('Login required')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Log in to LetsOrder' })).toBeVisible();
  await expect(page.getByText('Join an active gathering')).not.toBeVisible();
});

test('dish editor shows conflict dialog for stale edits', async ({ page, request }) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const user = await registerUser(request, 'E2E Chef', gathering.id);
  const participantId = user.participant?.id;
  expect(participantId).toBeTruthy();
  const menuItem = await createMenuItem(request, user.token, gathering.id, participantId!);

  await setAuth(page, user);
  await page.goto(`/menu/${gathering.invite_code}`);
  await expect(page.locator('h1.menu-title')).toHaveText(gathering.title);
  await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();

  await page.getByRole('button', { name: 'Edit item' }).click();
  await expect(page.getByText('Dish editor')).toBeVisible();
  const editor = page.getByRole('dialog', { name: 'Update this dish' });
  await expect(editor).toBeVisible();

  const concurrentUpdate = await request.patch(`/api/menu-items/${menuItem.id}`, {
    headers: { Authorization: `Bearer ${user.token}` },
    data: {
      updated_by: participantId,
      name: 'Server noodles',
      category: 'Vegetables',
      quantity: 2,
      unit: 'cups',
      owner_name: 'Remote Chef',
      reference_url: 'https://example.com/server-noodles',
      note: 'Latest server note',
      status: 'prepared',
      expected_revision: menuItem.revision,
    },
  });
  expect(concurrentUpdate.ok()).toBeTruthy();

  await editor.getByLabel('Dish name').fill('Stale noodles');
  await editor.getByLabel('Category').selectOption('Dessert');
  await editor.getByLabel('Qty').fill('3');
  await editor.getByLabel('Unit').selectOption('boxes');
  await editor.getByLabel('Status').selectOption('done');
  await editor.getByLabel('Reference link').fill('https://example.com/stale');
  await editor.getByLabel('Notes').fill('Stale local note');
  await editor.getByRole('button', { name: 'Save changes' }).click();

  await expect(page.getByText('Conflict detected')).toBeVisible();
  await expect(page.getByText('This dish changed while you were editing')).toBeVisible();
  await expect(page.getByText('Latest', { exact: true })).toBeVisible();
  await expect(page.getByText('Your Change', { exact: true })).toBeVisible();

  await page.getByRole('button', { name: 'Use latest' }).click();
  await expect(page.getByText('Loaded the latest dish. Review it, then save again if needed.')).toBeVisible();
  await expect(editor.getByLabel('Dish name')).toHaveValue('Server noodles');
  await expect(editor.getByLabel('Category')).toHaveValue('Vegetables');
  await expect(editor.getByLabel('Qty')).toHaveValue('2');
  await expect(editor.getByLabel('Unit')).toHaveValue('cups');
  await expect(editor.getByLabel('Status')).toHaveValue('prepared');
  await expect(editor.getByLabel('Chef')).toHaveValue('Remote Chef');
  await expect(editor.getByLabel('Reference link')).toHaveValue(
    'https://example.com/server-noodles',
  );
  await expect(editor.getByLabel('Notes')).toHaveValue('Latest server note');
});

test('remote menu edits and locking refresh another browser', async ({
  browser,
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const firstUser = await registerUser(
    request,
    `Realtime Chef A ${Date.now()}`,
    gathering.id,
  );
  const secondUser = await registerUser(
    request,
    `Realtime Chef B ${Date.now()}`,
    gathering.id,
  );
  const participantId = firstUser.participant?.id;
  expect(participantId).toBeTruthy();
  const menuItem = await createMenuItem(
    request,
    firstUser.token,
    gathering.id,
    participantId!,
  );
  const secondContext = await browser.newContext({
    baseURL: 'http://127.0.0.1:5173',
  });
  const secondPage = await secondContext.newPage();

  try {
    await setAuth(page, firstUser);
    await setAuth(secondPage, secondUser);
    const applicationSocket = (socket: { url(): string }) =>
      new URL(socket.url()).pathname === '/api/ws';
    const firstSocket = page.waitForEvent('websocket', {
      predicate: applicationSocket,
    });
    const secondSocket = secondPage.waitForEvent('websocket', {
      predicate: applicationSocket,
    });
    await Promise.all([
      page.goto(`/menu/${gathering.invite_code}`),
      secondPage.goto(`/menu/${gathering.invite_code}`),
    ]);
    await Promise.all([firstSocket, secondSocket]);
    await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();
    await expect(
      secondPage.getByRole('heading', { name: menuItem.name }),
    ).toBeVisible();

    const updatedName = `Realtime noodles ${Date.now()}`;
    await page.getByRole('button', { name: 'Edit item' }).click();
    await page.getByLabel('Dish name').fill(updatedName);
    const secondMenuRefresh = secondPage.waitForResponse(
      (response) =>
        response.request().method() === 'GET' &&
        response.url().includes(
          `/api/gatherings/${gathering.id}/menu-items`,
        ) &&
        response.ok(),
    );
    await page.getByRole('button', { name: 'Save changes' }).click();

    await secondMenuRefresh;
    await expect(
      secondPage.getByRole('heading', { name: updatedName }),
    ).toBeVisible();

    const lockResponse = await request.post(
      `/api/gatherings/${gathering.id}/lock`,
      { headers: { Authorization: `Bearer ${admin.token}` } },
    );
    expect(lockResponse.ok()).toBeTruthy();
    await expect(secondPage).toHaveURL(
      `/review/${gathering.invite_code}`,
    );
  } finally {
    await secondContext.close();
  }
});

test('reconnecting after a missed event reconciles the current menu', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const user = await registerUser(
    request,
    `Reconnect Chef ${Date.now()}`,
    gathering.id,
  );
  const participantId = user.participant?.id;
  expect(participantId).toBeTruthy();
  const menuItem = await createMenuItem(
    request,
    user.token,
    gathering.id,
    participantId!,
  );

  let connectionCount = 0;
  let closeCurrentSocket: (() => Promise<void>) | null = null;
  await page.routeWebSocket(
    (url) => new URL(url).pathname === '/api/ws',
    (websocket) => {
      websocket.connectToServer();
      connectionCount += 1;
      const closeSocket = () => websocket.close();
      closeCurrentSocket = closeSocket;
      websocket.onClose(() => {
        if (closeCurrentSocket === closeSocket) {
          closeCurrentSocket = null;
        }
      });
    },
  );

  await setAuth(page, user);
  await page.goto(`/menu/${gathering.invite_code}`);
  await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();
  await expect.poll(() => Boolean(closeCurrentSocket)).toBe(true);

  const connectionsBeforeDisconnect = connectionCount;
  const disconnect = closeCurrentSocket;
  expect(disconnect).toBeTruthy();
  await disconnect!();

  const updatedName = `Recovered noodles ${Date.now()}`;
  const updateResponse = await request.patch(`/api/menu-items/${menuItem.id}`, {
    headers: { Authorization: `Bearer ${user.token}` },
    data: {
      updated_by: participantId,
      name: updatedName,
      category: 'Main',
      quantity: 1,
      unit: 'plates',
      owner_name: 'E2E Chef',
      status: 'planned',
      expected_revision: menuItem.revision,
    },
  });
  expect(updateResponse.ok()).toBeTruthy();
  await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();
  await expect(page.getByRole('heading', { name: updatedName })).not.toBeVisible();

  await expect
    .poll(() => connectionCount, { timeout: 7_500 })
    .toBeGreaterThan(connectionsBeforeDisconnect);
  await expect(page.getByRole('heading', { name: updatedName })).toBeVisible();
});

test('authorized participant renders a protected photo while an unrelated account is denied', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const participant = await registerUser(
    request,
    `Protected Photo Viewer ${Date.now()}`,
    gathering.id,
  );
  const unrelatedResponse = await request.post('/api/auth/register', {
    data: { display_name: `Unrelated Viewer ${Date.now()}` },
  });
  expect(unrelatedResponse.ok()).toBeTruthy();
  const unrelated = (await unrelatedResponse.json()) as AuthResponse;
  const lockResponse = await request.post(
    `/api/gatherings/${gathering.id}/lock`,
    { headers: { Authorization: `Bearer ${admin.token}` } },
  );
  expect(lockResponse.ok()).toBeTruthy();

  await setAuth(page, participant);
  await page.goto(`/review/${gathering.invite_code}`);
  await expect(
    page.getByRole('heading', { name: `${gathering.title} review` }),
  ).toBeVisible();
  await page.getByLabel('Photo title').fill('Protected memory');
  const uploadResponsePromise = page.waitForResponse(
    (response) =>
      response.url().includes(`/api/gatherings/${gathering.id}/photos`) &&
      response.request().method() === 'POST',
  );
  await page.locator('input[type="file"]').setInputFiles({
    name: 'protected-memory.png',
    mimeType: 'image/png',
    buffer: Buffer.from(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
      'base64',
    ),
  });
  const uploadResponse = await uploadResponsePromise;
  expect(uploadResponse.ok()).toBeTruthy();
  const uploadBody = await uploadResponse.json();
  const protectedImage = page.locator('img[alt="Protected memory"]');
  await expect(protectedImage).toBeVisible();
  await expect
    .poll(() => protectedImage.evaluate((image) => image.naturalWidth))
    .toBeGreaterThan(0);
  await expect(protectedImage).toHaveAttribute('src', /^blob:/);

  const deniedResponse = await request.get(uploadBody.photo.file_url, {
    headers: { Authorization: `Bearer ${unrelated.token}` },
  });
  expect(deniedResponse.status()).toBe(403);
});

test('claimed host can update the deadline, lock, and archive from On Track', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const created = await createGatheringWithHostClaim(request, admin.token);
  const host = await registerUser(
    request,
    'E2E Host Claimant',
    created.gathering.id,
  );
  await setAuth(page, host);
  await page.addInitScript(
    ({ inviteCode, claimToken }) => {
      window.localStorage.setItem(
        `letsorder:${inviteCode}:access_token`,
        claimToken,
      );
    },
    {
      inviteCode: created.gathering.invite_code,
      claimToken: created.access_token,
    },
  );
  const claimResponse = page.waitForResponse(
    (response) =>
      response.url().includes(`/api/gatherings/${created.gathering.id}/host/claim`) &&
      response.request().method() === 'POST',
  );
  await page.goto(
    `/menu/${created.gathering.invite_code}#host_claim=${encodeURIComponent(created.access_token)}`,
  );
  expect((await claimResponse).ok()).toBeTruthy();
  await expect(page.locator('h1.menu-title')).toHaveText(created.gathering.title);
  expect(
    await page.evaluate(
      (inviteCode) =>
        window.localStorage.getItem(`letsorder:${inviteCode}:access_token`),
      created.gathering.invite_code,
    ),
  ).toBeNull();
  expect(await page.evaluate(() => window.location.hash)).toBe('');

  const participantsResponse = await request.get(
    `/api/gatherings/${created.gathering.id}/participants`,
    { headers: { Authorization: `Bearer ${host.token}` } },
  );
  expect(participantsResponse.ok()).toBeTruthy();
  const participantsBody = await participantsResponse.json();
  expect(participantsBody.participants).toHaveLength(1);
  expect(participantsBody.participants[0]).toMatchObject({
    id: host.participant?.id,
    user_id: host.user.id,
    role: 'host',
  });

  await page.goto(`/host/${created.gathering.invite_code}`);
  await expect(page.getByRole('heading', { name: 'Gathering on track' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Enter menu' })).toBeVisible();
  await expect(page.getByLabel('Menu editing deadline')).toBeVisible();

  await page.getByLabel('Menu editing deadline').fill('2099-08-15T12:00');
  const deadlineResponse = page.waitForResponse(
    (response) =>
      response.url().endsWith(`/api/gatherings/${created.gathering.id}`) &&
      response.request().method() === 'PATCH',
  );
  await page.getByRole('button', { name: 'Update deadline' }).click();
  expect((await deadlineResponse).ok()).toBeTruthy();

  const lockResponse = page.waitForResponse(
    (response) =>
      response.url().endsWith(`/api/gatherings/${created.gathering.id}/lock`) &&
      response.request().method() === 'POST',
  );
  await page.getByRole('button', { name: 'Lock menu now' }).click();
  expect((await lockResponse).ok()).toBeTruthy();

  await page.getByRole('button', { name: 'Archive gathering' }).click();
  const archiveDialog = page.getByRole('dialog', {
    name: `Archive "${created.gathering.title}"?`,
  });
  await expect(archiveDialog).toBeVisible();
  const archiveResponse = page.waitForResponse(
    (response) =>
      response.url().endsWith(`/api/gatherings/${created.gathering.id}`) &&
      response.request().method() === 'DELETE',
  );
  await archiveDialog.getByRole('button', { name: 'Yes, archive' }).click();
  expect((await archiveResponse).ok()).toBeTruthy();
  await expect(page).toHaveURL('/menus');
});

test('an archived active gathering is read-only on direct menu and review links', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const participant = await registerUser(
    request,
    `Archived Direct Link ${Date.now()}`,
    gathering.id,
  );
  const participantId = participant.participant?.id;
  expect(participantId).toBeTruthy();
  const menuItem = await createMenuItem(
    request,
    participant.token,
    gathering.id,
    participantId!,
  );

  const archiveResponse = await request.delete(
    `/api/gatherings/${gathering.id}`,
    { headers: { Authorization: `Bearer ${admin.token}` } },
  );
  expect(archiveResponse.ok()).toBeTruthy();
  const archivedBody = await archiveResponse.json();
  expect(archivedBody.gathering).toMatchObject({
    status: 'archived',
    is_locked: false,
  });

  await setAuth(page, participant);
  await page.goto(`/menu/${gathering.invite_code}?from=review`);
  await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Gathering archived' }),
  ).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Add dish' })).not.toBeVisible();

  await page.goto(`/review/${gathering.invite_code}`);
  await expect(
    page.getByRole('heading', { name: `${gathering.title} review` }),
  ).toBeVisible();
  await expect(page.getByText('Archived', { exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();
  await expect(page.getByText('Review is not ready yet')).not.toBeVisible();
  await expect(page.getByRole('button', { name: 'Upload photos' })).not.toBeVisible();
});

test('administrator review hides the participant-only photo upload control', async ({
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
  await page.goto(`/review/${gathering.invite_code}`);

  await expect(
    page.getByRole('heading', { name: `${gathering.title} review` }),
  ).toBeVisible();
  await expect(page.getByRole('button', { name: 'Upload photos' })).not.toBeVisible();
  await expect(
    page.getByText('Photo uploads are available to participants.'),
  ).toBeVisible();
});

test('admin sees gathering management controls on On Track', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  await setAuth(page, admin);
  await page.goto(`/host/${gathering.invite_code}`);

  await expect(page.getByLabel('Menu editing deadline')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Update deadline' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Lock menu now' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Archive gathering' })).toBeVisible();
});

test('participant can view On Track without management controls', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const displayName = `On Track Participant ${Date.now()}`;
  const participant = await registerUser(request, displayName, gathering.id);
  await setAuth(page, participant);
  await page.goto(`/host/${gathering.invite_code}`);

  await expect(page.locator('.participant-list').getByText(displayName)).toBeVisible();
  await expect(page.getByLabel('Menu editing deadline')).not.toBeVisible();
  await expect(page.getByRole('button', { name: 'Update deadline' })).not.toBeVisible();
  await expect(page.getByRole('button', { name: 'Lock menu now' })).not.toBeVisible();
  await expect(page.getByRole('button', { name: 'Archive gathering' })).not.toBeVisible();
});

test('authenticated users see a useful error state for an unavailable gathering', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  await setAuth(page, admin);
  await page.goto('/host/gathering-that-does-not-exist');

  await expect(page.getByRole('heading', { name: 'Gathering unavailable' })).toBeVisible();
  await expect(
    page.getByText('This gathering could not be loaded. Check the invitation or try again later.'),
  ).toBeVisible();
});
