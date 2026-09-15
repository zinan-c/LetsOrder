import { useEffect } from 'react';
import type { QueryClient } from '@tanstack/react-query';
import type { User } from '../types/auth';
import { getAuthToken } from '../utils/user';
import { createWebSocketTicket } from '../api/auth';
import { queryKeys } from '../api/queryKeys';

export default function useRealtimeRefresh(
  currentUser: User | null,
  queryClient: QueryClient,
) {
  useEffect(() => {
    const token = getAuthToken();
    if (!currentUser || !token) {
      return;
    }

    let socket: WebSocket | null = null;
    let cancelled = false;
    let reconnectTimer: number | undefined;
    let reconnectAttempt = 0;

    function reconcileQueries() {
      for (const queryKey of [
        queryKeys.gatherings,
        queryKeys.activeGatherings,
        queryKeys.gathering,
        ['menu-items'],
        ['menu-ratings'],
        ['participants'],
        ['activity-logs'],
        ['photos'],
      ]) {
        void queryClient.invalidateQueries({ queryKey });
      }
    }

    function scheduleReconnect() {
      if (cancelled || reconnectTimer !== undefined) {
        return;
      }

      const delay = Math.min(1000 * 2 ** reconnectAttempt, 30_000);
      reconnectAttempt += 1;
      reconnectTimer = window.setTimeout(() => {
        reconnectTimer = undefined;
        void connect();
      }, delay);
    }

    async function connect() {
      if (cancelled) {
        return;
      }

      try {
        const { ticket } = await createWebSocketTicket();
        if (cancelled) {
          return;
        }

        const apiBaseUrl = import.meta.env.VITE_API_BASE_URL ?? window.location.origin;
        const wsUrl = new URL('/api/ws', apiBaseUrl || window.location.origin);
        wsUrl.protocol = wsUrl.protocol === 'https:' ? 'wss:' : 'ws:';
        wsUrl.searchParams.set('ticket', ticket);
        socket = new WebSocket(wsUrl);
        socket.onopen = () => {
          reconnectAttempt = 0;
          reconcileQueries();
        };
        socket.onmessage = handleMessage;
        socket.onerror = () => {
          socket?.close();
        };
        socket.onclose = () => {
          socket = null;
          scheduleReconnect();
        };
      } catch {
        scheduleReconnect();
      }
    }

    function handleMessage(event: MessageEvent) {
      try {
        const message = JSON.parse(event.data) as {
          event?: string;
          gathering_id?: string | null;
        };

        if (message.event === 'active_gatherings_changed') {
          void queryClient.invalidateQueries({
            queryKey: queryKeys.activeGatherings,
          });
          return;
        }

        if (message.event !== 'refresh') {
          return;
        }

        queryClient.invalidateQueries({ queryKey: queryKeys.gatherings });
        queryClient.invalidateQueries({ queryKey: queryKeys.gathering });

        if (message.gathering_id) {
          queryClient.invalidateQueries({
            queryKey: queryKeys.menuItems(message.gathering_id),
          });
          queryClient.invalidateQueries({
            queryKey: queryKeys.menuRatings(message.gathering_id),
          });
          queryClient.invalidateQueries({
            queryKey: queryKeys.participants(message.gathering_id),
          });
          queryClient.invalidateQueries({
            queryKey: queryKeys.activityLogs(message.gathering_id),
          });
          queryClient.invalidateQueries({
            queryKey: queryKeys.photos(message.gathering_id),
          });
        }
      } catch {
        return;
      }
    }

    void connect();

    return () => {
      cancelled = true;
      if (reconnectTimer !== undefined) {
        window.clearTimeout(reconnectTimer);
      }
      socket?.close();
    };
  }, [currentUser, queryClient]);
}
