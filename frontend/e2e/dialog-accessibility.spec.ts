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
      title: `Dialog accessibility ${Date.now()}`,
      description: 'Gathering for dialog accessibility tests',
      host_name: 'Dialog Test Host',
      expires_at: '2099-07-14T12:00:00Z',
    },
  });
  expect(response.ok()).toBeTruthy();
  const body = await response.json();
  return body.gathering as Gathering;
}

async function registerUser(
  request: APIRequestContext,
  displayName: string,
  gatheringId?: string,
) {
  const response = await request.post('/api/auth/register', {
    data: {
      display_name: displayName,
      ...(gatheringId ? { gathering_id: gatheringId } : {}),
    },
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
      name: `Keyboard noodles ${Date.now()}`,
      category: 'Main',
      quantity: 1,
      unit: 'plates',
      owner_name: 'Keyboard Chef',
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

test('authentication dialog traps keyboard focus and isolates the app background', async ({
  page,
}) => {
  await page.goto('/join');

  const dialog = page.getByRole('dialog', { name: 'Log in to LetsOrder' });
  await expect(dialog).toBeVisible();
  await expect(page.getByLabel('Username')).toBeFocused();
  await expect(page.locator('#root')).toHaveAttribute('inert', '');

  await page.keyboard.press('Shift+Tab');
  await expect(page.getByRole('button', { name: 'First time? Click here' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByLabel('Username')).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(dialog).toBeVisible();
  await expect(page.locator('#root')).toHaveAttribute('inert', '');
});

test('menu card actions stay separate from navigation and restore focus after delete cancellation', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  await setAuth(page, admin);
  await page.goto('/menus');

  const menuLink = page.getByRole('link', { name: new RegExp(gathering.title) });
  const menuCard = page.locator('article.menu-list-row').filter({ has: menuLink });
  const deleteButton = menuCard.getByRole('button', { name: 'Delete', exact: true });
  await expect(menuLink).toBeVisible();
  await expect(menuCard).not.toHaveAttribute('role', 'link');

  await deleteButton.focus();
  await page.keyboard.press('Enter');

  const dialog = page.getByRole('dialog', {
    name: `Delete Menu "${gathering.title}"?`,
  });
  await expect(dialog).toBeVisible();
  await expect(dialog).toHaveAttribute('aria-labelledby', 'delete-menu-title');
  await expect(page.locator('#root')).toHaveAttribute('inert', '');
  const confirmButton = dialog.getByRole('button', { name: 'Yes, delete' });
  const cancelButton = dialog.getByRole('button', { name: 'Cancel' });
  await expect(confirmButton).toBeFocused();

  await page.keyboard.press('Tab');
  await expect(cancelButton).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(confirmButton).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(cancelButton).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(dialog).not.toBeVisible();
  await expect(deleteButton).toBeFocused();
  await expect(page).toHaveURL(/\/menus$/);

  await menuLink.focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(new RegExp(`/menu/${gathering.invite_code}$`));
});

test('dish editor traps focus and restores the edit trigger', async ({ page, request }) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const user = await registerUser(request, `Dish editor user ${Date.now()}`, gathering.id);
  const participantId = user.participant?.id;
  expect(participantId).toBeTruthy();
  const menuItem = await createMenuItem(request, user.token, gathering.id, participantId!);

  await setAuth(page, user);
  await page.goto(`/menu/${gathering.invite_code}`);
  await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();

  const editButton = page.getByRole('button', { name: 'Edit item' });
  await editButton.focus();
  await page.keyboard.press('Enter');

  const dialog = page.getByRole('dialog', { name: 'Update this dish' });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByLabel('Dish name')).toBeFocused();
  await expect(page.locator('#root')).toHaveAttribute('inert', '');

  const closeButton = dialog.getByRole('button', { name: 'Close dish editor' });
  const cancelButton = dialog.getByRole('button', { name: 'Cancel' });
  await closeButton.focus();
  await page.keyboard.press('Shift+Tab');
  await expect(cancelButton).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(closeButton).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(dialog).not.toBeVisible();
  await expect(editButton).toBeFocused();
});

test('mandatory join dialog stays open on Escape while trapping focus', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const user = await registerUser(request, `Join dialog user ${Date.now()}`);

  await page.route(
    `**/api/gatherings/invite/${gathering.invite_code}/participants`,
    async (route) => {
      const response = await route.fetch();
      const body = await response.json();
      await route.fulfill({
        response,
        json: { ...body, participant: null },
      });
    },
  );

  await setAuth(page, user);
  await page.goto(`/menu/${gathering.invite_code}`);

  const dialog = page.getByRole('dialog', { name: 'Tell us who is editing' });
  await expect(dialog).toBeVisible();
  const displayName = dialog.getByLabel('Your display name');
  const joinButton = dialog.getByRole('button', { name: 'Join menu' });
  await expect(displayName).toBeFocused();
  await page.locator('#root').evaluate((root) => {
    if (!(root as HTMLElement).inert) {
      throw new Error('app root is not inert while join dialog is open');
    }
  });

  await page.keyboard.press('Shift+Tab');
  await expect(joinButton).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(displayName).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(dialog).toBeVisible();
  await expect(displayName).toBeFocused();
});

test('host management dialog has a name and restores focus after Escape', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  for (let index = 0; index < 5; index += 1) {
    await registerUser(request, `Participant ${index} ${Date.now()}`, gathering.id);
  }

  await setAuth(page, admin);
  await page.goto(`/host/${gathering.invite_code}`);
  const moreButton = page.getByRole('button', { name: 'More...' }).first();
  await expect(moreButton).toBeVisible();
  await moreButton.focus();
  await page.keyboard.press('Enter');

  const dialog = page.getByRole('dialog', { name: 'All participants' });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator('h2')).toHaveText('All participants');
  await expect(page.locator('#root')).toHaveAttribute('inert', '');
  const closeButton = dialog.getByRole('button', { name: 'Close dialog' });
  await expect(closeButton).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(closeButton).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(dialog).not.toBeVisible();
  await expect(moreButton).toBeFocused();
});

test('conflict dialog takes focus over the editor and restores it on Escape', async ({
  page,
  request,
}) => {
  const admin = await loginAdmin(request);
  const gathering = await createGathering(request, admin.token);
  const user = await registerUser(request, `Conflict dialog user ${Date.now()}`, gathering.id);
  const participantId = user.participant?.id;
  expect(participantId).toBeTruthy();
  const menuItem = await createMenuItem(request, user.token, gathering.id, participantId!);

  await setAuth(page, user);
  await page.goto(`/menu/${gathering.invite_code}`);
  await expect(page.getByRole('heading', { name: menuItem.name })).toBeVisible();
  await page.getByRole('button', { name: 'Edit item' }).click();
  await expect(page.getByRole('dialog', { name: 'Update this dish' })).toBeVisible();

  const concurrentUpdate = await request.patch(`/api/menu-items/${menuItem.id}`, {
    headers: { Authorization: `Bearer ${user.token}` },
    data: {
      updated_by: participantId,
      name: 'Server side noodles',
      category: 'Main',
      quantity: 2,
      unit: 'plates',
      owner_name: 'Remote Chef',
      status: 'prepared',
      expected_revision: menuItem.revision,
    },
  });
  expect(concurrentUpdate.ok()).toBeTruthy();

  await page.getByLabel('Dish name').fill('Local noodles');
  await page.getByRole('button', { name: 'Save changes' }).click();

  const dialog = page.getByRole('dialog', {
    name: 'This dish changed while you were editing',
  });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole('button', { name: 'Use latest' })).toBeFocused();
  await expect(page.locator('#root')).toHaveAttribute('inert', '');
  const useMine = dialog.getByRole('button', { name: 'Use mine' });
  const cancel = dialog.getByRole('button', { name: 'Cancel' });
  await page.keyboard.press('Tab');
  await expect(useMine).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(cancel).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(dialog.getByRole('button', { name: 'Use latest' })).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(dialog).not.toBeVisible();
  const editorDialog = page.getByRole('dialog', { name: 'Update this dish' });
  await expect(editorDialog).toBeVisible();
  await expect(
    editorDialog.getByRole('button', { name: 'Close dish editor' }),
  ).toBeFocused();
});
