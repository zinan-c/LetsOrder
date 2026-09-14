import { Link, Route, Routes, useLocation } from 'react-router-dom';
import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import CreateGatheringPage from './pages/CreateGatheringPage';
import HostDashboardPage from './pages/HostDashboardPage';
import GatheringPage from './pages/GatheringPage';
import MenusPage from './pages/MenusPage';
import ReviewPage from './pages/ReviewPage';
import SettingsPage from './pages/SettingsPage';
import JoinGatheringPage from './pages/JoinGatheringPage';
import AuthModal from './components/AuthModal';
import RequireAuth from './components/RequireAuth';
import PageCard from './components/PageCard';
import { ApiError } from './api/client';
import { getMe, login, register } from './api/auth';
import type { User } from './types/auth';
import useRealtimeRefresh from './hooks/useRealtimeRefresh';
import {
  clearAuthSession,
  getAuthToken,
  getCurrentUser,
  setAuthSession,
  USER_CHANGED_EVENT,
} from './utils/user';

function inviteCodeFromPath(pathname: string) {
  const match = pathname.match(/^\/(?:menu|host|review)\/([^/?#]+)/);
  return match?.[1];
}

const SESSION_RETRY_DELAYS_MS = [1000, 2000, 4000];
const SESSION_RECOVERY_MESSAGE =
  'We could not verify your session. Your saved login is still here.';

function isDefinitiveSessionFailure(error: unknown) {
  return error instanceof ApiError && error.status === 401;
}

export default function App() {
  const location = useLocation();
  const queryClient = useQueryClient();
  const [currentUser, setCurrentUser] = useState<User | null>(() => getCurrentUser());
  const [authMode, setAuthMode] = useState<'login' | 'register'>('login');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [generatedPassword, setGeneratedPassword] = useState<string | null>(null);
  const [sessionCheckVersion, setSessionCheckVersion] = useState(0);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [isCheckingSession, setIsCheckingSession] = useState(() =>
    Boolean(getAuthToken()),
  );
  const inviteCode = useMemo(
    () => inviteCodeFromPath(location.pathname),
    [location.pathname],
  );
  const isAdmin = currentUser?.role === 'admin';
  const isAuthenticated = Boolean(currentUser && getAuthToken());
  useRealtimeRefresh(currentUser, queryClient);

  const loginMutation = useMutation({
    mutationFn: () => login(username.trim(), password),
    onSuccess: (response) => {
      setAuthSession(response.token, response.user);
      setCurrentUser(response.user);
      setPassword('');
      setGeneratedPassword(null);
    },
  });
  const registerMutation = useMutation({
    mutationFn: () => register(displayName.trim(), undefined, inviteCode),
    onSuccess: (response) => {
      setAuthSession(response.token, response.user);
      setCurrentUser(response.user);
      setUsername(response.user.username);
      setDisplayName(response.user.display_name);
      setGeneratedPassword(response.generated_password ?? null);
    },
  });

  useEffect(() => {
    function handleUserChanged(event: Event) {
      const user = event instanceof CustomEvent ? (event.detail as User | null) : null;
      queryClient.clear();
      setCurrentUser(user);
      setIsCheckingSession(false);
    }

    window.addEventListener(USER_CHANGED_EVENT, handleUserChanged);

    return () => {
      window.removeEventListener(USER_CHANGED_EVENT, handleUserChanged);
    };
  }, [queryClient]);

  useEffect(() => {
    const token = getAuthToken();
    if (!token) {
      setCurrentUser(null);
      setSessionError(null);
      setIsCheckingSession(false);
      return;
    }

    let ignore = false;
    let retryTimeout: number | undefined;

    function waitBeforeRetry(delay: number) {
      return new Promise<void>((resolve) => {
        retryTimeout = window.setTimeout(resolve, delay);
      });
    }

    async function validateSession() {
      setIsCheckingSession(true);
      setSessionError(null);

      for (let attempt = 0; attempt <= SESSION_RETRY_DELAYS_MS.length; attempt += 1) {
        try {
          const response = await getMe();
          if (ignore) {
            return;
          }

          setAuthSession(token, response.user);
          setCurrentUser(response.user);
          setSessionError(null);
          setIsCheckingSession(false);
          return;
        } catch (error) {
          if (ignore) {
            return;
          }

          if (isDefinitiveSessionFailure(error)) {
            clearAuthSession();
            setCurrentUser(null);
            setSessionError(null);
            setIsCheckingSession(false);
            return;
          }

          const retryDelay = SESSION_RETRY_DELAYS_MS[attempt];
          if (retryDelay !== undefined) {
            await waitBeforeRetry(retryDelay);
            if (ignore) {
              return;
            }
            continue;
          }

          setSessionError(SESSION_RECOVERY_MESSAGE);
          setIsCheckingSession(false);
        }
      }
    }

    validateSession();

    return () => {
      ignore = true;
      if (retryTimeout !== undefined) {
        window.clearTimeout(retryTimeout);
      }
    };
  }, [sessionCheckVersion]);

  function retrySessionCheck() {
    setSessionError(null);
    setSessionCheckVersion((version) => version + 1);
  }

  function handleLogin(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    loginMutation.mutate();
  }

  function handleRegister(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!displayName.trim()) {
      return;
    }

    registerMutation.mutate();
  }

  return (
    <div className="app-shell">
      <header className="site-header">
        <span className="brand">LetsOrder</span>
        <nav>
          {isAdmin ? <Link to="/">Initiate</Link> : null}
          <Link to="/menus">Menus</Link>
          {currentUser ? <Link to="/settings">Setting</Link> : null}
        </nav>
      </header>

      <main>
        {sessionError ? (
          <div className="session-status" role="alert">
            <p>{SESSION_RECOVERY_MESSAGE} Check your connection and try again.</p>
            <button type="button" onClick={retrySessionCheck}>
              Retry
            </button>
          </div>
        ) : null}
        <Routes>
          <Route
            path="/"
            element={
              <RequireAuth
                isAuthenticated={isAuthenticated}
                isCheckingSession={isCheckingSession}
              >
                {isAdmin ? <CreateGatheringPage /> : <NotFoundPage />}
              </RequireAuth>
            }
          />
          <Route
            path="/join"
            element={
              <RequireAuth
                isAuthenticated={isAuthenticated}
                isCheckingSession={isCheckingSession}
              >
                <JoinGatheringPage />
              </RequireAuth>
            }
          />
          <Route
            path="/menus"
            element={
              <RequireAuth
                isAuthenticated={isAuthenticated}
                isCheckingSession={isCheckingSession}
              >
                <MenusPage />
              </RequireAuth>
            }
          />
          <Route
            path="/menu/:inviteCode"
            element={
              <RequireAuth
                isAuthenticated={isAuthenticated}
                isCheckingSession={isCheckingSession}
              >
                <GatheringPage />
              </RequireAuth>
            }
          />
          <Route
            path="/host/:inviteCode"
            element={
              <RequireAuth
                isAuthenticated={isAuthenticated}
                isCheckingSession={isCheckingSession}
              >
                <HostDashboardPage />
              </RequireAuth>
            }
          />
          <Route
            path="/review/:inviteCode"
            element={
              <RequireAuth
                isAuthenticated={isAuthenticated}
                isCheckingSession={isCheckingSession}
              >
                <ReviewPage />
              </RequireAuth>
            }
          />
          <Route
            path="/settings"
            element={
              <RequireAuth
                isAuthenticated={isAuthenticated}
                isCheckingSession={isCheckingSession}
              >
                <SettingsPage />
              </RequireAuth>
            }
          />
          <Route path="*" element={<NotFoundPage />} />
        </Routes>
      </main>

      {!currentUser || generatedPassword ? (
        <AuthModal
          authMode={authMode}
          displayName={displayName}
          generatedPassword={generatedPassword}
          loginMutation={loginMutation}
          password={password}
          registerMutation={registerMutation}
          username={username}
          onAuthModeChange={setAuthMode}
          onContinueGeneratedPassword={() => setGeneratedPassword(null)}
          onDisplayNameChange={setDisplayName}
          onLogin={handleLogin}
          onPasswordChange={setPassword}
          onRegister={handleRegister}
          onUsernameChange={setUsername}
        />
      ) : null}
    </div>
  );
}

function NotFoundPage() {
  return (
    <PageCard
      eyebrow="Page not found"
      title="We could not find that page"
      description="Check the URL or return to the menus list."
    />
  );
}
