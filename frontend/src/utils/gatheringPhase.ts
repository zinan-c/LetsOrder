import type { GatheringStatus } from '../types/gathering';

export type GatheringPhase = 'draft' | 'active' | 'locked' | 'archived';

type GatheringLifecycle = {
  status: GatheringStatus;
  is_locked: boolean;
};

export function getGatheringPhase(
  gathering: GatheringLifecycle,
): GatheringPhase {
  if (gathering.status === 'archived') {
    return 'archived';
  }

  if (gathering.status === 'locked' || gathering.is_locked) {
    return 'locked';
  }

  return gathering.status;
}

export function isGatheringEditable(gathering: GatheringLifecycle) {
  const phase = getGatheringPhase(gathering);
  return phase === 'draft' || phase === 'active';
}

export function isGatheringReviewable(gathering: GatheringLifecycle) {
  const phase = getGatheringPhase(gathering);
  return phase === 'locked' || phase === 'archived';
}
