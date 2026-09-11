# LetsOrder Code Review — 2026-09-09

Review date: 2026-09-09

Reviewed revision: `68d9382`

Scope: all files under `docs/`, all version-controlled backend and frontend
source code, database migrations, development scripts, backend integration
tests, frontend end-to-end tests, and dependency manifests.

This review records P1 through P3 findings. No P0 issue was identified during
the review. Line references apply to revision `68d9382`.

Resolution audit date: 2026-09-11

Resolution-audited revision: `faa1658`

All ten P1 findings have been addressed in separate commits. The original
finding text and line references below are retained as the historical basis for
each change; each P1 section now includes its resolution and regression
coverage. P2 and P3 findings remain open unless explicitly marked otherwise.

| Finding | Status | Resolution commit |
| --- | --- | --- |
| P1.1 | Resolved | `e68e9b7` |
| P1.2 | Resolved | `edb4653` |
| P1.3 | Resolved | `e49c2ee` |
| P1.4 | Resolved | `d2b4795` |
| P1.5 | Resolved | `3a329bf` |
| P1.6 | Resolved | `06c46f6` |
| P1.7 | Resolved | `4b500a6` |
| P1.8 | Resolved | `bc2fe43` |
| P1.9 | Resolved | `a3e22b9` |
| P1.10 | Resolved | `faa1658` |

## Priority Definitions

| Priority | Definition |
| --- | --- |
| P1 | Security, data-integrity, reliability, or core-workflow defect that should be fixed before the next release. |
| P2 | Important correctness, resilience, accessibility, or maintainability issue for the next development stage. |
| P3 | Lower-risk consistency, tooling, cleanup, or developer-experience improvement. |

## P1 Findings — Resolved

### P1.1 — Menu writes can succeed after a gathering is locked — Resolved

`ensure_gathering_editable` checks the gathering state before the menu-item
transaction begins:

- `backend/src/services/gathering_service/common.rs:111`
- `backend/src/services/gathering_service/menu_items.rs:52`
- `backend/src/services/gathering_service/menu_items.rs:113`

A lock or deadline update can commit after this check and before the menu item
is inserted or updated. The later write does not include a gathering-state
condition, so a dish can be created or changed after the gathering has become
locked. This violates the core state-machine invariant that menu writes are
allowed only while the gathering is active and unlocked.

Recommended action:

- Recheck gathering state in the same transaction as the menu write, or make
  the write conditional on the current gathering state.
- Apply equivalent transactional state checks to other phase-sensitive writes.
- Add concurrent lock-versus-create and lock-versus-update tests.

Resolution: commit `e68e9b7` makes menu creation and update conditional on the
current gathering phase and participant membership in the write statement.
Concurrent lock-versus-create and lock-versus-update integration tests verify
that requests waiting behind a lock cannot persist a post-lock mutation.

### P1.2 — Automatic expiry locking can overwrite a successful deadline extension — Resolved

Both request-triggered expiry synchronization and the background locking job
select an expired gathering first and update it later:

- `backend/src/services/gathering_service/common.rs:157`
- `backend/src/services/gathering_service/common.rs:164`
- `backend/src/services/gathering_service/locking.rs:65`
- `backend/src/services/gathering_service/locking.rs:87`

Their UPDATE predicates check that the gathering is still active, but do not
check that its current `expires_at` value is still expired. If a Host extends
the deadline after the initial read, a stale expiry operation can lock the
gathering anyway and override the intended extension.

Recommended action:

- Include `expires_at <= current_time` in the locking UPDATE predicate.
- Treat zero affected rows as a benign concurrent state change.
- Add concurrency tests covering deadline extension against both request-time
  synchronization and the background job.

Resolution: commit `edb4653` adds unlocked-state and current-expiry predicates
to request-time and background UPDATE statements. Zero-row updates are benign,
and focused tests cover deadline extension after both stale reads and stale
background candidate selection.

### P1.3 — The previous administrator password can survive environment rotation — Resolved

The administrator has a special login branch only when the supplied password
matches the current `LETSORDER_ADMIN_PASSWORD` value:

- `backend/src/services/auth_service.rs:26`
- `backend/src/services/auth_service.rs:34`
- `backend/src/services/auth_service.rs:47`

When the supplied password does not match the current environment value, login
falls through to normal database password verification. After an operator
changes the environment password and restarts the service, the database can
still contain the old administrator hash. The old password therefore remains
valid until a successful login with the new password refreshes the stored row,
and it may remain valid indefinitely if the new password is never used.

Recommended action:

- Never allow the reserved `suite-admin` username to fall through to normal
  database authentication.
- Reconcile the administrator row with configuration during startup, or make
  the environment secret the sole administrator credential authority.
- Add a restart/password-rotation regression test proving that the old secret
  is rejected immediately.

Resolution: commit `e49c2ee` injects the configured administrator password into
application state and makes `suite-admin` a closed authentication branch. The
restart/rotation regression test proves the old secret is rejected immediately
against the same database while the new secret succeeds.

### P1.4 — Protected uploaded photos cannot be displayed by the current frontend — Resolved

The backend protects `/resources/uploads/{filename}` with Bearer-token and
gathering-membership checks:

- `backend/src/routes/gatherings.rs:54`
- `backend/src/routes/gatherings.rs:74`

The Review page renders the returned relative URL directly as an image source:

- `frontend/src/pages/ReviewPage.tsx:287`
- `frontend/src/pages/ReviewPage.tsx:291`

An `<img>` request does not read the Bearer token from `localStorage` and cannot
attach the `Authorization` header used by `apiRequest`. The request therefore
receives `403 Forbidden`. When the frontend and API are hosted on different
origins, the relative URL also resolves against the frontend origin rather than
`VITE_API_BASE_URL`.

Recommended action:

- Fetch the image through an authenticated client and render a managed object
  URL, or provide a short-lived signed URL or secure cookie-based media flow.
- Resolve media URLs against the configured API base when deployments use
  separate origins.
- Revoke object URLs when no longer needed.
- Add a browser test that uploads and visibly renders a protected photo for an
  authorized participant while denying an unrelated account.

Resolution: commit `d2b4795` fetches protected images with the current Bearer
token, resolves paths against `VITE_API_BASE_URL`, and rejects foreign origins
before attaching credentials. `ProtectedImage` renders managed Blob URLs with
loading/error states and revokes them on replacement or unmount. Playwright
coverage verifies visible image decoding and unrelated-account denial.

### P1.5 — Realtime events do not refresh the main collaborative menu — Resolved

The realtime hook invalidates TanStack Query keys:

- `frontend/src/hooks/useRealtimeRefresh.ts:78`
- `frontend/src/hooks/useRealtimeRefresh.ts:81`

`GatheringPage`, however, stores the gathering, participant list, and menu
items in component-local state and loads them through an imperative effect:

- `frontend/src/pages/GatheringPage.tsx:81`
- `frontend/src/pages/GatheringPage.tsx:82`
- `frontend/src/pages/GatheringPage.tsx:83`
- `frontend/src/pages/GatheringPage.tsx:161`

There are no active query observers for the invalidated menu and participant
keys on this page. Changes made by another participant, including menu edits
and locking, therefore do not update the main collaboration screen.

Recommended action:

- Move gathering, participant, and menu server state to TanStack Query using
  the same keys invalidated by the realtime hook, or explicitly bridge realtime
  events to the page's reload function.
- Add a two-browser end-to-end test proving that a remote menu edit and lock are
  reflected without navigation or manual reload.

Resolution: commit `3a329bf` moves gathering, participant, and menu-item server
state to active TanStack Query observers and centralizes their query keys.
Writes update the cache, realtime invalidation refetches the open menu, and a
remote lock redirects to Review. The two-browser test covers remote rename and
lock propagation.

### P1.6 — “Use latest” keeps stale uncontrolled form values — Resolved

The conflict handler replaces `editingItem` with the latest server item:

- `frontend/src/pages/GatheringPage.tsx:472`
- `frontend/src/pages/GatheringPage.tsx:477`

The editor fields are uncontrolled and use `defaultValue`; their keys contain
only the menu-item ID:

- `frontend/src/components/DishEditorModal.tsx:77`
- `frontend/src/components/DishEditorModal.tsx:80`
- `frontend/src/components/DishEditorModal.tsx:84`
- `frontend/src/components/DishEditorModal.tsx:107`
- `frontend/src/components/DishEditorModal.tsx:110`

The latest version has the same item ID, so React does not remount these fields
and `defaultValue` does not update them. The UI claims that it loaded the latest
dish while continuing to show the stale draft. A subsequent save can overwrite
the latest server values even though the user selected “Use latest.”

Recommended action:

- Use controlled editor state and reset it from the selected item, or remount
  the form using a key that includes the revision.
- Add an end-to-end assertion for the actual field values after selecting
  “Use latest,” not only for the informational message.

Resolution: commit `06c46f6` replaces the uncontrolled form and direct DOM
recommendation writes with one controlled editor draft. Choosing `Use latest`
replaces every editable field from the latest item. Playwright assertions cover
name, category, quantity, unit, status, Chef, reference URL, and notes.

### P1.7 — The normal browser Host-claim flow leaves a phantom participant — Resolved

The browser joins the current account to the gathering before submitting the
Host claim:

- `frontend/src/pages/GatheringPage.tsx:161`
- `frontend/src/pages/GatheringPage.tsx:163`
- `frontend/src/pages/GatheringPage.tsx:180`
- `frontend/src/pages/GatheringPage.tsx:182`

When the backend sees that the claimant already has a participant row, it
demotes the original unbound Host row to `participant` instead of consuming it:

- `backend/src/services/gathering_service/gatherings.rs:136`
- `backend/src/services/gathering_service/gatherings.rs:143`
- `backend/src/services/gathering_service/gatherings.rs:145`

The existing bound participant is correctly upgraded to Host, but the unbound
row remains visible as an ordinary participant. Participant counts are
inflated, the participant list contains a person with no account, and the
phantom name can appear as a Chef option. This also contradicts the documented
claim flow, which says that the unbound Host record is consumed.

Recommended action:

- Reassign any audit references that must be preserved, then remove or otherwise
  exclude the consumed unbound Host row from participant semantics.
- Clear the consumed claim token from browser storage after success.
- Extend the Host-claim regression test to assert the final participant count,
  roles, user bindings, and absence of an unbound phantom participant.

Resolution: commit `4b500a6` upgrades the claimant's bound participant,
reassigns audit references, and deletes the consumed placeholder in one
transaction. It records `host_claimed`, clears the temporary browser token and
URL fragment, and verifies one final bound Host with no phantom row.

### P1.8 — Photo-write compensation does not cover transaction setup or statement failures — Resolved

The upload file is created before the database transaction begins:

- `backend/src/services/gathering_service/photos.rs:122`
- `backend/src/services/gathering_service/photos.rs:131`
- `backend/src/services/gathering_service/photos.rs:149`

Cleanup is performed only when writing the file itself fails or when
`transaction.commit()` fails. Errors from `pool.begin()`, the photo INSERT, or
the activity-log INSERT return through `?` before the file is deleted:

- `backend/src/services/gathering_service/photos.rs:149`
- `backend/src/services/gathering_service/photos.rs:150`
- `backend/src/services/gathering_service/photos.rs:169`
- `backend/src/services/gathering_service/photos.rs:180`

These paths create orphaned files and do not meet the compensation guarantee in
the service design.

Recommended action:

- Put all post-file-write database operations behind one result boundary and
  delete the new file on every error path.
- Prefer an RAII-style cleanup guard that is disarmed only after a successful
  commit.
- Add failure-injection tests for transaction acquisition, metadata insertion,
  activity logging, and commit.

Resolution: commit `bc2fe43` puts transaction acquisition, metadata insertion,
activity insertion, and commit behind one persistence result boundary. Every
database error removes the newly written file without hiding the original
failure. Failure injection covers begin, both INSERT stages, and commit with
database and filesystem residue assertions.

### P1.9 — The documented 8 MiB photo limit is effectively 2 MiB — Resolved

The service declares and checks an 8 MiB file limit:

- `backend/src/services/gathering_service/photos.rs:20`
- `backend/src/services/gathering_service/photos.rs:88`

The photo route does not configure Axum's `DefaultBodyLimit`:

- `backend/src/routes/gatherings.rs:44`
- `backend/src/routes/gatherings.rs:46`

Axum's `Multipart` extractor applies a 2 MiB request-body limit by default, so
many ordinary phone photos are rejected before the 8 MiB business validation is
reached.

Recommended action:

- Apply a route-specific request limit slightly larger than 8 MiB to account for
  multipart framing, while retaining the exact file-size check in the service.
- Add tests immediately below, at, and above the supported file-size boundary.

Resolution: commit `a3e22b9` applies a shared 9 MiB route request allowance
while retaining the exact 8 MiB file-field limit. API tests cover immediately
below, exactly at, and immediately above 8 MiB, plus a request exceeding the
route allowance and returning `413 Payload Too Large`.

### P1.10 — Backend Host permissions and frontend Host capabilities are inconsistent — Resolved

The backend authorizes both administrators and claimed Hosts to update the
deadline, lock, and archive a gathering. The Host dashboard derives management
visibility only from the global administrator role:

- `backend/src/services/gathering_service/common.rs:122`
- `backend/src/services/gathering_service/common.rs:143`
- `frontend/src/pages/HostDashboardPage.tsx:201`
- `frontend/src/pages/HostDashboardPage.tsx:334`

A claimed Host can open the dashboard but cannot use the management operations
that the backend explicitly permits. This mismatch is already identified as a
P1 product decision in `docs/DEVELOPMENT_PLAN.md`.

Recommended action:

- Decide whether claimed Hosts are intended to manage gatherings in the UI.
- If yes, derive `canManageGathering` from the authenticated user's bound
  participant role and expose the appropriate controls.
- If no, narrow the backend authorization and update the role/API documentation.
- Cover Admin, Host, and Participant behavior in browser tests.

Resolution: the product decision is that claimed Hosts manage their own
gathering. Commit `faa1658` derives `canManageGathering` from the authenticated
user ID and their bound `host` participant role, exposes deadline, lock, and
archive controls to Hosts and Admin, and keeps them hidden from Participants.
Backend coverage exercises all three Host operations; Playwright covers the
Admin, Host, and Participant UI boundaries. README, the development plan, and
the service design now describe the same capability model.

## P2 Findings

### P2.1 — Archived gatherings can be presented as editable in the frontend

The backend permits archiving an active gathering without setting `is_locked`:

- `backend/src/services/gathering_service/gatherings.rs:330`
- `backend/src/services/gathering_service/gatherings.rs:339`

The menu page derives editability only from `is_locked` and ignores `status`:

- `frontend/src/pages/GatheringPage.tsx:514`
- `frontend/src/pages/GatheringPage.tsx:517`

A participant following an old direct link to a gathering archived while
active can see enabled add/edit controls. Every save is then rejected by the
backend. The Review page also treats the gathering as not ready because it uses
the same lock flag rather than the complete state machine.

Recommended action:

- Derive frontend phase and capabilities from both `status` and `is_locked`.
- Define the intended review behavior for gatherings archived directly from
  active state.
- Add direct-link tests for archived-active and archived-locked gatherings.

### P2.2 — Dependent query failures are rendered as legitimate empty content

The Review page converts missing menu, rating, and photo query data to empty
collections without rendering each query's error state:

- `frontend/src/pages/ReviewPage.tsx:32`
- `frontend/src/pages/ReviewPage.tsx:38`
- `frontend/src/pages/ReviewPage.tsx:41`
- `frontend/src/pages/ReviewPage.tsx:47`
- `frontend/src/pages/ReviewPage.tsx:53`
- `frontend/src/pages/ReviewPage.tsx:93`

The Host dashboard similarly treats participant and activity query failures as
empty lists:

- `frontend/src/pages/HostDashboardPage.tsx:216`
- `frontend/src/pages/HostDashboardPage.tsx:223`
- `frontend/src/pages/HostDashboardPage.tsx:288`

A `403`, transient network error, or server failure can therefore be displayed
as “No final menu items,” “No photos,” “No participants,” or “No activity.”
This violates the development-plan requirement that failures never look like
valid empty data.

Recommended action:

- Give every dependent query distinct loading, error, and empty states.
- Preserve retry or recovery actions where appropriate.
- Add browser coverage for `403`, `404`, `500`, and network interruption.

### P2.3 — Several business mutations and their audit records are not atomic

The following operations commit their primary mutation before inserting the
activity log:

- Gathering archive: `backend/src/services/gathering_service/gatherings.rs:339`
- Deadline update and reopen: `backend/src/services/gathering_service/gatherings.rs:389`
- Manual and automatic lock: `backend/src/services/gathering_service/locking.rs:27`
- Rating update: `backend/src/services/gathering_service/ratings.rs:69`
- Photo caption update and delete: `backend/src/services/gathering_service/photos.rs:220`

If the activity insert fails, the endpoint returns an error even though the
business mutation is already committed. Retrying may then produce a conflict,
repeat an operation, or generate a misleading audit sequence.

Recommended action:

- Use one transaction for each business mutation and its audit record.
- Make management actions record the actual Host or administrator identity when
  the audit model supports it.
- Add rollback and retry-behavior tests for each operation.

### P2.4 — CPU- and memory-intensive work runs directly on async workers

Image decoding is synchronous and happens before dimensions are checked:

- `backend/src/services/gathering_service/photos.rs:93`
- `backend/src/services/gathering_service/photos.rs:98`

The allowed dimensions can still require hundreds of MiB of decoded memory.
Argon2 hashing is also performed synchronously in async request paths:

- `backend/src/services/auth_service.rs:94`
- `backend/src/services/auth_service.rs:738`

Registration is public, can be performed without a gathering, and has no
throttling. Concurrent registrations and crafted compressed images can occupy
Tokio worker threads, consume significant CPU or memory, and reduce service
availability.

Recommended action:

- Configure decoder width, height, and allocation limits before decoding.
- Run decoding and password hashing through `spawn_blocking` or a bounded worker
  pool.
- Add registration throttling and decide whether invitation-less registration
  should remain supported.
- Add resource-limit and concurrency tests.

### P2.5 — Rating summaries are readable outside the locked phase

`list_menu_ratings` verifies only that the gathering exists:

- `backend/src/services/gathering_service/ratings.rs:12`
- `backend/src/services/gathering_service/ratings.rs:17`

It does not enforce the post-lock rule used by rating writes and photo APIs.
For example, a gathering that was locked and then reopened can expose its prior
rating summary through the API while the documented phase says ratings are
available only after locking.

Recommended action:

- Enforce the documented phase consistently, or explicitly change the contract
  if pre-lock rating visibility is intended.
- Add active, locked, reopened, and archived phase tests for rating reads.

### P2.6 — Invite-code allocation has a check-then-insert race

Invite-code generation queries for an available value before the gathering
transaction begins:

- `backend/src/services/gathering_service/common.rs:276`
- `backend/src/services/gathering_service/common.rs:281`
- `backend/src/services/gathering_service/gatherings.rs:41`
- `backend/src/services/gathering_service/gatherings.rs:43`

Two concurrent requests creating the same ASCII title can select the same code.
The database unique constraint rejects one insertion, but the service surfaces
that as a database error rather than retrying with the next suffix.

Recommended action:

- Treat the unique constraint as authoritative and retry allocation after an
  invite-code conflict, following the username-allocation approach.
- Add a concurrent same-title creation test.

### P2.7 — Realtime refresh omits the active-gathering query

The `/join` page uses the `['active-gatherings']` query key:

- `frontend/src/pages/JoinGatheringPage.tsx:21`

The realtime hook invalidates gathering-detail and gathering-list keys, but not
the active-gathering key:

- `frontend/src/hooks/useRealtimeRefresh.ts:78`
- `frontend/src/hooks/useRealtimeRefresh.ts:79`

New, locked, expired, or archived gatherings can remain stale on the join page
until another TanStack Query refetch trigger occurs.

Recommended action:

- Invalidate `['active-gatherings']` for relevant refresh events.
- Add a browser test for active-list removal after a remote lock or expiry.

### P2.8 — Modal accessibility and keyboard behavior are incomplete

The authentication, menu editor, conflict, delete, participant, and activity
dialogs declare `role="dialog"` and `aria-modal="true"`, but do not consistently
provide:

- Initial focus appropriate to every dialog.
- Focus trapping.
- Escape-key dismissal where dismissal is allowed.
- Focus restoration after closing.
- An inert or otherwise inaccessible background.
- A programmatic label for the generic Host dashboard modal.

Representative locations:

- `frontend/src/components/AuthModal.tsx:39`
- `frontend/src/components/DishEditorModal.tsx:56`
- `frontend/src/components/ConflictModal.tsx:23`
- `frontend/src/pages/MenusPage.tsx:110`
- `frontend/src/pages/HostDashboardPage.tsx:491`

Recommended action:

- Introduce one tested dialog primitive that owns focus and dismissal behavior.
- Ensure every dialog has an accessible name and error/status announcements.
- Add keyboard-only and accessibility-focused browser tests.

### P2.9 — Remaining cross-layer regressions need broader runtime coverage — Partially resolved

The P1 remediation commits added focused coverage for protected-photo
rendering and denial, remote menu updates and locking, all `Use latest` field
values, browser Host-claim cleanup, menu-write/lock races, stale expiry races,
administrator password rotation, upload compensation stages, upload size
boundaries, and Admin/Host/Participant management capabilities.

Remaining gaps include:

- WebSocket reconnect, lag recovery, and event-isolation behavior beyond the
  real two-browser refresh path.
- Direct-link behavior across active, locked, reopened, and archived phases.
- Dependent-query `403`, `404`, `500`, and network-interruption presentation.
- Active-gathering list removal after a remote lock, expiry, or archive.

Recommended action:

- Add the remaining multi-page and failure-state Playwright scenarios.
- Keep documentation coverage claims tied to concrete test names and successful
  CI executions.

## P3 Findings

### P3.1 — Missing authentication is reported inconsistently as 403 instead of 401

Most business-route token helpers return `Forbidden` when the Authorization
header is absent or malformed:

- `backend/src/routes/auth.rs:110`
- `backend/src/routes/auth.rs:117`
- `backend/src/routes/gatherings.rs:426`
- `backend/src/routes/gatherings.rs:428`
- `backend/src/routes/chefs.rs:44`
- `backend/src/routes/chefs.rs:46`

The service design defines `401` for an invalid or expired session. The frontend
also clears its session only on `401`:

- `frontend/src/api/client.ts:34`

Recommended action:

- Return `401 Unauthorized` for missing, malformed, invalid, or expired
  authentication credentials.
- Reserve `403 Forbidden` for an authenticated identity lacking permission.
- Add a shared authentication extractor to remove duplicated parsing behavior.

### P3.2 — Playwright can reuse stale services and persistent test data

The Playwright configuration uses fixed ports, a fixed database path, and
`reuseExistingServer: true`:

- `frontend/playwright.config.ts:12`
- `frontend/playwright.config.ts:15`
- `frontend/playwright.config.ts:18`
- `frontend/playwright.config.ts:20`
- `frontend/playwright.config.ts:26`

Tests can silently connect to an unrelated development server on the expected
port or reuse data from an earlier run. This weakens reproducibility and can
hide configuration regressions.

Recommended action:

- Allocate isolated ports, database files, and resource directories per run.
- Disable server reuse in CI and remove test artifacts during controlled setup
  and teardown.
- Preserve traces and logs only as explicit test artifacts.

### P3.3 — Custom backend ports are not propagated to the Vite proxy

Development scripts allow `PORT` to override the backend listener:

- `scripts/dev.sh:7`
- `scripts/backend.sh:7`

The Vite proxy always targets port 8080:

- `frontend/vite.config.ts:8`
- `frontend/vite.config.ts:9`
- `frontend/vite.config.ts:10`
- `frontend/vite.config.ts:11`

Starting the complete environment with a custom backend port leaves the
frontend proxy pointed at the wrong service.

Recommended action:

- Derive the proxy target from an explicit development environment variable and
  pass it through the startup script.
- Add a startup smoke test using non-default ports.

### P3.4 — Prototype pages and mock data remain in the production source tree

`InviteLandingPage` and `mockGathering.ts` are no longer routed by `App.tsx`, but
remain compiled source:

- `frontend/src/pages/InviteLandingPage.tsx:1`
- `frontend/src/data/mockGathering.ts:1`
- `frontend/src/App.tsx:150`

The unused page also contains obsolete participant-token storage and fallback
prototype behavior. Keeping it increases documentation and maintenance drift.

Recommended action:

- Remove the prototype path and mock data if they are no longer supported, or
  explicitly route, document, and test their intended purpose.

### P3.5 — Host claim credentials remain in browser storage after consumption — Resolved with P1.7

The administrator creation flow stores the Host claim token in `localStorage`:

- `frontend/src/pages/CreateGatheringPage.tsx:34`

The successful claim flow removes the URL fragment but not the stored token:

- `frontend/src/pages/GatheringPage.tsx:182`
- `frontend/src/pages/GatheringPage.tsx:185`

The Host dashboard can continue to display a claim URL containing an already
consumed credential:

- `frontend/src/pages/HostDashboardPage.tsx:195`
- `frontend/src/pages/HostDashboardPage.tsx:198`
- `frontend/src/pages/HostDashboardPage.tsx:313`

Recommended action:

- Remove the temporary claim-token storage after successful consumption.
- Distinguish an expired/consumed claim from a transient claim failure and show
  an explicit user-facing state.

Resolution: commit `4b500a6` removes the per-gathering claim token after a
successful claim and clears the claim fragment from browser history. Explicit
terminal-versus-transient claim error messaging remains a lower-priority UX
enhancement.

### P3.6 — The quality-gate documentation and implementation have drifted

`scripts/check.sh` runs Rust formatting, check, Clippy, tests, frontend lint,
build, and Playwright:

- `scripts/check.sh:6`
- `scripts/check.sh:7`
- `scripts/check.sh:9`
- `scripts/check.sh:10`

The README description lists only a subset of those checks:

- `README.md:475`
- `README.md:481`

The historical body of `docs/CODE_REVIEW.md` also presents already-resolved
findings before its later execution-status section, which makes the current
state harder to identify. This drift is already acknowledged in
`docs/DEVELOPMENT_PLAN.md`.

Recommended action:

- Update the README to describe the exact check pipeline.
- Keep historical reviews clearly archived and use a concise current-risk
  document for the active revision.

## Product Boundaries Requiring Explicit Confirmation

The following behaviors appear intentional in the current documentation and
were therefore not classified as defects, but they should remain explicit:

1. Every authenticated account can list all active gatherings, including their
   invite codes, through `GET /api/gatherings/active` and can join one without a
   separately supplied invitation secret.
2. Join endpoints and registration-by-gathering-ID do not consistently restrict
   joining to the active phase. Decide whether late joining is required for
   historical review access.
3. All participants may upload photos after locking, while only administrators
   may rename or delete them.
4. Session tokens remain in plaintext in SQLite and browser `localStorage` as an
   explicitly documented MVP risk.

## Verification Status

| Check | Result |
| --- | --- |
| Frontend ESLint | Passed after the final P1 remediation at `faa1658` |
| TypeScript type checking | Passed after the final P1 remediation at `faa1658` |
| Vite production build | Passed after the final P1 remediation at `faa1658` |
| Git staged-diff whitespace checks | Passed for every P1 remediation commit |
| Rust formatting, Clippy, and tests | Could not run because the local Homebrew Rust 1.91.1 compiler cannot load against LLVM 22.1.8 due to a dynamic-library symbol mismatch |
| Playwright | Regression scenarios were added but could not execute because backend startup depends on the unavailable Rust toolchain |
| P1 resolution audit | All ten findings map to current code changes and focused regression coverage; no contradictory P1 implementation was found |

The Rust toolchain failure occurred before project compilation and is an
environment problem, not evidence that backend or browser checks pass or fail.
The original 2026-09-09 review itself made no repository modifications; the
resolution commits and this audit were applied afterward.
