import { FormEvent, useEffect, useMemo, useRef, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useLocation, useNavigate, useParams } from 'react-router-dom';
import {
  claimHost,
  getGatheringByInviteCode,
  joinGathering,
  joinGatheringByInviteCode,
  listParticipants,
  type GetGatheringResponse,
  type ListParticipantsResponse,
} from '../api/gatherings';
import {
  createMenuItem,
  listDishRecommendations,
  listMenuItems,
  updateMenuItem,
  type MenuItemsResponse,
  type UpdateMenuItemPayload,
} from '../api/menuItems';
import { ApiError } from '../api/client';
import { queryKeys } from '../api/queryKeys';
import ConflictModal from '../components/ConflictModal';
import DishCard from '../components/DishCard';
import DishEditorModal from '../components/DishEditorModal';
import GatheringSummary from '../components/GatheringSummary';
import JoinMenuModal from '../components/JoinMenuModal';
import MenuFilters from '../components/MenuFilters';
import type { Participant } from '../types/gathering';
import type { DishRecommendation, MenuItem, MenuItemStatus } from '../types/menu';
import {
  getCookieUser,
  getCurrentUser,
  setCookieUser,
  USER_CHANGED_EVENT,
} from '../utils/user';

function participantStorageKey(inviteCode?: string) {
  return `letsorder:${inviteCode ?? 'unknown'}:participant_id`;
}

interface MenuItemConflict {
  latestItem: MenuItem;
  pendingPayload: UpdateMenuItemPayload;
}

const EMPTY_PARTICIPANTS: Participant[] = [];
const EMPTY_MENU_ITEMS: MenuItem[] = [];

function normalizeReferenceUrl(value: FormDataEntryValue | null) {
  const text = String(value ?? '').trim();
  const url = text
    .split(/\s+/)
    .map((part) => part.replace(/[，,。.!！?？）)】\]]+$/u, ''))
    .find((part) => part.startsWith('http://') || part.startsWith('https://'));

  return url ?? text;
}

function buildUpdatePayload(
  formData: FormData,
  participantId: string,
  currentUser: string,
  expectedRevision: number,
): UpdateMenuItemPayload {
  return {
    updated_by: participantId,
    name: String(formData.get('name') ?? '').trim(),
    category: String(formData.get('category') ?? '').trim(),
    quantity: Number(formData.get('quantity') || 1),
    unit: String(formData.get('unit') ?? '').trim(),
    owner_name: String(formData.get('owner_name') ?? '').trim() || currentUser,
    reference_url: normalizeReferenceUrl(formData.get('reference_url')),
    note: String(formData.get('note') ?? '').trim(),
    status: String(formData.get('status') ?? 'planned') as MenuItemStatus,
    expected_revision: expectedRevision,
  };
}

export default function GatheringPage() {
  const { inviteCode } = useParams();
  const location = useLocation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const dishEditorFormRef = useRef<HTMLFormElement | null>(null);
  const [editingItem, setEditingItem] = useState<MenuItem | null>(null);
  const [isEditorOpen, setIsEditorOpen] = useState(false);
  const [selectedChef, setSelectedChef] = useState(() => getCookieUser());
  const [chefRecommendations, setChefRecommendations] = useState<DishRecommendation[]>([]);
  const [isLoadingRecommendations, setIsLoadingRecommendations] = useState(false);
  const [gatheringSession, setGatheringSession] = useState<{
    inviteCode: string;
    gatheringId: string;
  } | null>(null);
  const [currentUser, setCurrentUser] = useState(() => getCookieUser());
  const [displayName, setDisplayName] = useState(() => getCookieUser());
  const [participantId, setParticipantId] = useState<string | null>(() =>
    localStorage.getItem(participantStorageKey(inviteCode)),
  );
  const [joinError, setJoinError] = useState<string | null>(null);
  const [isJoining, setIsJoining] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const [conflict, setConflict] = useState<MenuItemConflict | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [statusFilter, setStatusFilter] = useState<'all' | MenuItemStatus>('all');
  const [categoryFilter, setCategoryFilter] = useState('all');
  const gatheringId =
    gatheringSession && gatheringSession.inviteCode === inviteCode
      ? gatheringSession.gatheringId
      : null;
  const gatheringQuery = useQuery({
    queryKey: queryKeys.gatheringByInviteCode(inviteCode),
    queryFn: () => getGatheringByInviteCode(inviteCode ?? ''),
    enabled: Boolean(inviteCode && gatheringId),
    retry: false,
  });
  const currentGathering = gatheringQuery.data?.gathering ?? null;
  const participantsQuery = useQuery({
    queryKey: queryKeys.participants(gatheringId ?? undefined),
    queryFn: () => listParticipants(gatheringId ?? ''),
    enabled: Boolean(gatheringId),
    retry: false,
  });
  const participants = participantsQuery.data?.participants ?? EMPTY_PARTICIPANTS;
  const menuItemsQuery = useQuery({
    queryKey: queryKeys.menuItems(gatheringId ?? undefined),
    queryFn: () => listMenuItems(gatheringId ?? ''),
    enabled: Boolean(gatheringId),
    retry: false,
  });
  const menuItems = menuItemsQuery.data?.menu_items ?? EMPTY_MENU_ITEMS;
  const categoryFilterOptions = useMemo(
    () =>
      [
        ...new Set(
          menuItems.map((item) => item.category ?? 'Other').filter(Boolean),
        ),
      ].sort(),
    [menuItems],
  );
  const filteredMenuItems = menuItems.filter((item) => {
    const matchesStatus =
      statusFilter === 'all' ? true : item.status === statusFilter;
    const matchesCategory =
      categoryFilter === 'all'
        ? true
        : (item.category ?? 'Other') === categoryFilter;

    return matchesStatus && matchesCategory;
  });
  const sortedMenuItems = [...filteredMenuItems].sort((left, right) => {
    if (left.status === right.status) {
      return 0;
    }

    if (left.status === 'cancelled') {
      return 1;
    }

    if (right.status === 'cancelled') {
      return -1;
    }

    return 0;
  });
  const canUseApi = Boolean(gatheringId && participantId);
  const isReviewReturn =
    new URLSearchParams(location.search).get('from') === 'review';

  useEffect(() => {
    function handleUserChanged(event: Event) {
      const user = event instanceof CustomEvent ? event.detail : null;
      const name = user?.display_name ?? '';
      setCurrentUser(name);
      setDisplayName(name);
      setSelectedChef(name);
      setParticipantId(null);
    }

    window.addEventListener(USER_CHANGED_EVENT, handleUserChanged);

    return () => {
      window.removeEventListener(USER_CHANGED_EVENT, handleUserChanged);
    };
  }, []);

  useEffect(() => {
    if (!inviteCode) {
      return;
    }

    const currentInviteCode = inviteCode;
    let ignore = false;

    async function loadMenuItems() {
      try {
        const joinResponse = await joinGatheringByInviteCode(currentInviteCode);
        if (ignore) {
          return;
        }

        const gathering = joinResponse.gathering;
        if (!gathering) {
          throw new Error('Missing gathering response.');
        }

        queryClient.setQueryData<GetGatheringResponse>(
          queryKeys.gatheringByInviteCode(currentInviteCode),
          { gathering },
        );
        setLoadError(null);
        let effectiveParticipant = joinResponse.participant;
        const hostClaimToken = new URLSearchParams(
          window.location.hash.replace(/^#/, ''),
        ).get('host_claim');
        if (hostClaimToken && getCurrentUser()?.role !== 'admin') {
          try {
            effectiveParticipant = (
              await claimHost(gathering.id, hostClaimToken)
            ).participant;
            localStorage.removeItem(
              `letsorder:${currentInviteCode}:access_token`,
            );
            window.history.replaceState(
              null,
              '',
              `${window.location.pathname}${window.location.search}`,
            );
          } catch {
            effectiveParticipant = joinResponse.participant;
          }
        }

        if (effectiveParticipant) {
          setParticipantId(effectiveParticipant.id);
          localStorage.setItem(
            participantStorageKey(currentInviteCode),
            effectiveParticipant.id,
          );
        } else {
          setParticipantId(null);
          localStorage.removeItem(participantStorageKey(currentInviteCode));
        }

        setGatheringSession({
          inviteCode: currentInviteCode,
          gatheringId: gathering.id,
        });

        const cookieUser = getCookieUser();
        if (cookieUser) {
          setCurrentUser(cookieUser);
          setDisplayName(cookieUser);
        }

      } catch {
        if (!ignore) {
          setGatheringSession(null);
          queryClient.removeQueries({
            queryKey: queryKeys.gatheringByInviteCode(currentInviteCode),
            exact: true,
          });
          setLoadError('Could not load this menu. Please check your access or try again.');
        }
      }
    }

    loadMenuItems();

    return () => {
      ignore = true;
    };
  }, [currentUser, inviteCode, queryClient]);

  useEffect(() => {
    if (currentGathering?.is_locked && inviteCode && !isReviewReturn) {
      navigate(`/review/${inviteCode}`, { replace: true });
    }
  }, [currentGathering?.is_locked, inviteCode, isReviewReturn, navigate]);

  useEffect(() => {
    const chefName = selectedChef.trim();
    if (!isEditorOpen || !chefName) {
      setChefRecommendations([]);
      setIsLoadingRecommendations(false);
      return;
    }

    let ignore = false;

    async function loadDishRecommendations() {
      setIsLoadingRecommendations(true);

      try {
        const response = await listDishRecommendations(chefName);
        if (!ignore) {
          setChefRecommendations(response.recommendations);
        }
      } catch {
        if (!ignore) {
          setChefRecommendations([]);
        }
      } finally {
        if (!ignore) {
          setIsLoadingRecommendations(false);
        }
      }
    }

    loadDishRecommendations();

    return () => {
      ignore = true;
    };
  }, [isEditorOpen, selectedChef]);

  const ownerOptions = useMemo(() => {
    const names = new Set(
      participants
        .filter((participant) => participant.display_name !== 'suite-admin')
        .map((participant) => participant.display_name)
        .filter(Boolean),
    );

    if (currentUser && currentUser !== 'suite-admin') {
      names.add(currentUser);
    }

    if (editingItem?.owner_name && editingItem.owner_name !== 'suite-admin') {
      names.add(editingItem.owner_name);
    }

    return [...names];
  }, [currentUser, editingItem?.owner_name, participants]);

  async function handleJoinMenu(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();

    if (!gatheringId || !inviteCode) {
      return;
    }

    const name = displayName.trim();
    if (!name) {
      setJoinError('Your display name is required.');
      return;
    }

    setIsJoining(true);
    setJoinError(null);

    try {
      const response = await joinGathering(gatheringId, name);
      const participant = response.participant;
      if (!participant) {
        throw new Error('System admin does not join menus as a participant.');
      }
      localStorage.setItem(
        participantStorageKey(inviteCode),
        participant.id,
      );
      localStorage.setItem(
        `letsorder:${inviteCode}:access_token`,
        response.access_token,
      );
      setCookieUser(name);
      setCurrentUser(name);
      setParticipantId(participant.id);
      queryClient.setQueryData<ListParticipantsResponse>(
        queryKeys.participants(gatheringId),
        (current) => ({
          participants: current
            ? [
                participant,
                ...current.participants.filter((item) => item.id !== participant.id),
              ]
            : [participant],
        }),
      );
    } catch (error) {
      setJoinError(error instanceof Error ? error.message : 'Failed to join menu.');
    } finally {
      setIsJoining(false);
    }
  }

  function openAddDish() {
    if (isCurrentMenuLocked || (gatheringId && !participantId)) {
      return;
    }

    setEditingItem(null);
    setSelectedChef(currentUser);
    setSaveError(null);
    setIsEditorOpen(true);
  }

  function openEditDish(item: MenuItem) {
    if (isCurrentMenuLocked || (gatheringId && !participantId)) {
      return;
    }

    setEditingItem(item);
    setSelectedChef(item.owner_name ?? currentUser);
    setSaveError(null);
    setIsEditorOpen(true);
  }

  function closeEditor() {
    setIsEditorOpen(false);
    setEditingItem(null);
    setConflict(null);
  }

  function fillInput(name: string, value: string | number | null | undefined) {
    const field = dishEditorFormRef.current?.elements.namedItem(name);
    if (
      field instanceof HTMLInputElement ||
      field instanceof HTMLSelectElement ||
      field instanceof HTMLTextAreaElement
    ) {
      field.value = String(value ?? '');
    }
  }

  function applyRecommendation(item: DishRecommendation) {
    fillInput('name', item.name);
    fillInput('category', item.category ?? 'Main');
    fillInput('quantity', item.quantity);
    fillInput('unit', item.unit ?? 'plates');
    fillInput('reference_url', item.reference_url ?? '');
    fillInput('note', item.note ?? '');
    fillInput('status', 'planned');
  }

  function cacheMenuItem(menuItem: MenuItem) {
    queryClient.setQueryData<MenuItemsResponse>(
      queryKeys.menuItems(menuItem.gathering_id),
      (current) => {
        if (!current) {
          return { menu_items: [menuItem] };
        }

        const itemIndex = current.menu_items.findIndex(
          (item) => item.id === menuItem.id,
        );
        if (itemIndex === -1) {
          return { menu_items: [...current.menu_items, menuItem] };
        }

        return {
          menu_items: current.menu_items.map((item) =>
            item.id === menuItem.id ? menuItem : item,
          ),
        };
      },
    );
  }

  async function handleSaveMenuItem(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();

    const formData = new FormData(event.currentTarget);
    const name = String(formData.get('name') ?? '').trim();

    if (!name) {
      setSaveError('Dish name is required.');
      return;
    }

    setIsSaving(true);
    setSaveError(null);

    try {
      if (!canUseApi || !gatheringId || !participantId) {
        throw new Error('You need to join this menu before editing dishes.');
      }

      if (editingItem) {
        const pendingPayload = buildUpdatePayload(
          formData,
          participantId,
          currentUser,
          editingItem.revision,
        );
        const response = await updateMenuItem(editingItem.id, pendingPayload);

        cacheMenuItem(response.menu_item);
      } else {
        const response = await createMenuItem(gatheringId, {
          created_by: participantId,
          name,
          category: String(formData.get('category') ?? '').trim(),
          quantity: Number(formData.get('quantity') || 1),
          unit: String(formData.get('unit') ?? '').trim(),
          owner_name:
            String(formData.get('owner_name') ?? '').trim() || currentUser,
          reference_url: normalizeReferenceUrl(formData.get('reference_url')),
          note: String(formData.get('note') ?? '').trim(),
          status: String(formData.get('status') ?? 'planned') as MenuItemStatus,
        });

        cacheMenuItem(response.menu_item);
      }

      closeEditor();
    } catch (error) {
      if (error instanceof ApiError && error.status === 409) {
        const body = error.body as { latest_menu_item?: MenuItem } | null;
        if (editingItem && body?.latest_menu_item && participantId) {
          setConflict({
            latestItem: body.latest_menu_item,
            pendingPayload: buildUpdatePayload(
              formData,
              participantId,
              currentUser,
              body.latest_menu_item.revision,
            ),
          });
          cacheMenuItem(body.latest_menu_item);
          return;
        }
      }

      setSaveError(
        error instanceof Error ? error.message : 'Failed to save menu item.',
      );
    } finally {
      setIsSaving(false);
    }
  }

  function useLatestConflictItem() {
    if (!conflict) {
      return;
    }

    setEditingItem(conflict.latestItem);
    setSelectedChef(conflict.latestItem.owner_name ?? currentUser);
    setConflict(null);
    setSaveError('Loaded the latest dish. Review it, then save again if needed.');
  }

  async function forceSaveConflictItem() {
    if (!conflict || !editingItem) {
      return;
    }

    setIsSaving(true);
    setSaveError(null);

    try {
      const response = await updateMenuItem(editingItem.id, conflict.pendingPayload);
      cacheMenuItem(response.menu_item);
      setConflict(null);
      closeEditor();
    } catch (error) {
      setSaveError(
        error instanceof Error ? error.message : 'Failed to save menu item.',
      );
    } finally {
      setIsSaving(false);
    }
  }

  const currentTitle = currentGathering?.title ?? 'Menu unavailable';
  const currentDescription = currentGathering?.description ?? '';
  const currentExpiresAt = currentGathering?.expires_at ?? new Date().toISOString();
  const currentInviteCode =
    currentGathering?.invite_code ?? inviteCode ?? 'unknown';
  const isCurrentMenuLocked = currentGathering?.is_locked ?? false;
  const isAdmin = getCurrentUser()?.role === 'admin';
  const needsDisplayName = Boolean(currentGathering && !participantId && !isAdmin);
  const canEditMenu = Boolean(participantId) && !isCurrentMenuLocked;
  const adminAddDishHint = isAdmin && !participantId && !isCurrentMenuLocked;
  const serverStateError =
    loadError ??
    (gatheringQuery.isError && !gatheringQuery.data
      ? 'Could not load this menu. Please check your access or try again.'
      : null) ??
    (participantsQuery.isError && !participantsQuery.data
      ? 'Could not load menu participants. Please try again.'
      : null) ??
    (menuItemsQuery.isError && !menuItemsQuery.data
      ? 'Could not load menu items. Please try again.'
      : null);

  return (
    <div className="menu-workspace">
      <section>
        <div className="page-heading-row">
          <div>
            <p className="eyebrow">Menu workspace · {currentInviteCode}</p>
            <h1 className="menu-title">{currentTitle}</h1>
            <p className="lead">
              Add dishes, claim prep work, and keep the family menu tidy before
              it locks.
            </p>
          </div>
          {!needsDisplayName ? (
            <div className="add-dish-action">
              <button
                disabled={!canEditMenu}
                type="button"
                onClick={openAddDish}
              >
                {isCurrentMenuLocked ? 'Menu locked' : 'Add dish'}
              </button>
              {adminAddDishHint ? (
                <p className="action-hint">
                  Admin can manage this gathering, but dishes must be edited by
                  participants.
                </p>
              ) : null}
            </div>
          ) : null}
        </div>

        {serverStateError ? <p className="error">{serverStateError}</p> : null}

        {!needsDisplayName ? (
          <>
            <GatheringSummary
              title={currentTitle}
              description={currentDescription}
              inviteCode={currentInviteCode}
              expiresAt={currentExpiresAt}
              isLocked={isCurrentMenuLocked}
              participantCount={undefined}
            />

            <MenuFilters
              categoryFilter={categoryFilter}
              categoryOptions={categoryFilterOptions}
              expiresAt={currentExpiresAt}
              isLocked={isCurrentMenuLocked}
              statusFilter={statusFilter}
              onCategoryFilterChange={setCategoryFilter}
              onStatusFilterChange={setStatusFilter}
            />

            <div className="dish-list">
              {sortedMenuItems.map((item) => (
                <DishCard
                  item={item}
                  key={item.id}
                  readOnly={!canEditMenu}
                  onEdit={openEditDish}
                />
              ))}
            </div>
          </>
        ) : null}
      </section>

      {needsDisplayName ? (
        <JoinMenuModal
          displayName={displayName}
          error={joinError}
          isJoining={isJoining}
          onDisplayNameChange={setDisplayName}
          onSubmit={handleJoinMenu}
        />
      ) : null}

      {isEditorOpen ? (
        <DishEditorModal
          chefRecommendations={chefRecommendations}
          editingItem={editingItem}
          formRef={dishEditorFormRef}
          isLoadingRecommendations={isLoadingRecommendations}
          isSaving={isSaving}
          ownerOptions={ownerOptions}
          saveError={saveError}
          selectedChef={selectedChef}
          onApplyRecommendation={applyRecommendation}
          onClose={closeEditor}
          onSelectedChefChange={setSelectedChef}
          onSubmit={handleSaveMenuItem}
        />
      ) : null}

      {conflict ? (
        <ConflictModal
          conflict={conflict}
          isSaving={isSaving}
          onCancel={() => setConflict(null)}
          onUseLatest={useLatestConflictItem}
          onUseMine={forceSaveConflictItem}
        />
      ) : null}
    </div>
  );
}
