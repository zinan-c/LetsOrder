import type { FormEvent } from 'react';
import AccessibleDialog from './AccessibleDialog';

interface JoinMenuModalProps {
  displayName: string;
  error: string | null;
  isJoining: boolean;
  onDisplayNameChange: (value: string) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}

export default function JoinMenuModal({
  displayName,
  error,
  isJoining,
  onDisplayNameChange,
  onSubmit,
}: JoinMenuModalProps) {
  return (
    <AccessibleDialog
      closeOnBackdrop={false}
      closeOnEscape={false}
      labelledBy="join-menu-title"
      onClose={() => undefined}
    >
      <form
        className="confirm-modal join-menu-modal"
        onSubmit={onSubmit}
      >
        <div>
          <p className="card-kicker">Join menu</p>
          <h2 id="join-menu-title">Tell us who is editing</h2>
          <p>
            Enter your name before viewing or changing this menu, so the host can
            see who changed what.
          </p>
        </div>
        <label>
          Your display name
          <input
            required
            autoFocus
            minLength={1}
            pattern=".*\S.*"
            value={displayName}
            placeholder="Grandma Lin"
            onChange={(event) => onDisplayNameChange(event.target.value)}
          />
        </label>
        {error ? <p className="error">{error}</p> : null}
        <button disabled={isJoining} type="submit">
          {isJoining ? 'Joining...' : 'Join menu'}
        </button>
      </form>
    </AccessibleDialog>
  );
}
