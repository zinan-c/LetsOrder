export const queryKeys = {
  gatherings: ['gatherings'] as const,
  gatheringsForUser: (userId?: string) => ['gatherings', userId] as const,
  activeGatherings: ['active-gatherings'] as const,
  gathering: ['gathering'] as const,
  gatheringByInviteCode: (inviteCode?: string) =>
    ['gathering', inviteCode] as const,
  menuItems: (gatheringId?: string) => ['menu-items', gatheringId] as const,
  menuRatings: (gatheringId?: string) =>
    ['menu-ratings', gatheringId] as const,
  participants: (gatheringId?: string) =>
    ['participants', gatheringId] as const,
  activityLogs: (gatheringId?: string) =>
    ['activity-logs', gatheringId] as const,
  photos: (gatheringId?: string) => ['photos', gatheringId] as const,
};
