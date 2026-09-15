# LetsOrder Code Review — 2026-09-13

## Review Context

- Review date: 2026-09-13
- Reviewed revision: 0e1a4b5 (fix: restore realtime refresh across browsers)
- Scope: all documentation under docs/, all backend Rust code, database migrations, backend tests, frontend TypeScript/TSX/CSS, scripts, and project configuration
- Review type: full-stack, read-only source review with local static checks and tests
- Priority scale:
  - P0: an immediately exploitable or catastrophic production issue
  - P1: a serious correctness, security, or data-integrity issue that should block release
  - P2: an important reliability, behavior, or maintainability issue
  - P3: a lower-risk quality, consistency, accessibility, documentation, or operational issue

No P0 finding was identified. The current review found three P1 findings, thirteen P2 findings, and six P3 findings.

## Executive Summary

The codebase has improved substantially since the previous review. In particular, the earlier P1 findings documented on 2026-09-09 are largely addressed, and the end-to-end suite now exercises the primary user journeys successfully.

The remaining release-blocking risks are concentrated in session revocation and state-transition concurrency:

1. Changing the configured administrator password does not invalidate existing administrator sessions.
2. A gathering locked by a normal request after its deadline does not produce an audit event or realtime refresh.
3. Rating and photo mutations can pass their post-lock check, race with a host reopening the gathering, and then commit while the gathering is active.

The repository's aggregate quality gate is also currently red because Rust formatting, strict Clippy, and one backend integration test fail.

---

## P1 Findings

### P1.1 — Administrator password rotation does not revoke existing administrator sessions

#### Evidence

- backend/src/services/auth_service.rs:37-44 loads the current configured administrator password for future authentication.
- backend/src/services/auth_service.rs:398-425 validates an existing bearer token independently of the current administrator password.
- backend/src/services/auth_service.rs:632-658 authorizes the system administrator without checking whether the credential version has changed.

#### Impact

Rotating the administrator password prevents new logins with the old password, but it does not invalidate administrator sessions that were issued before the rotation. A copied or compromised token therefore remains usable until its normal expiry, which can be as long as the remaining portion of the 48-hour session lifetime.

Password rotation is normally an incident-response control. Leaving old privileged sessions active defeats a significant part of that control and permits continued administrative access after the operator believes the credential has been replaced.

#### Recommendation

Introduce explicit administrator session revocation. Reasonable designs include:

- revoking all system-administrator sessions when the configured password changes;
- storing a credential or session version and embedding that version in administrator sessions; or
- persisting a password-change timestamp and rejecting sessions issued before it.

The chosen mechanism should work across process restarts and multiple backend instances if those are supported.

#### Regression coverage

Add tests that:

1. log in as the administrator;
2. rotate the administrator password;
3. verify that the existing token is rejected;
4. verify that the old password cannot create a new session; and
5. verify that the new password can create a valid session.

---

### P1.2 — Request-triggered deadline locking emits neither an audit log nor a realtime refresh

#### Evidence

- backend/src/routes/common.rs:157-181 synchronously changes an expired gathering to the locked state when a request observes it.
- backend/src/routes/gatherings.rs:133-141 invokes that synchronization while serving a gathering, but does not publish a realtime event afterward.
- backend/src/main.rs:58-65 publishes refresh events only for gatherings returned by the background auto-lock job.

#### Failure scenario

1. A gathering deadline passes.
2. Before the background job locks it, a normal GET request observes the expired gathering.
3. That request performs the database transition to locked.
4. The background job subsequently finds no active row to update.
5. No realtime event is published, and no lock activity is recorded for the request-triggered transition.

Other connected clients can consequently retain an active, editable view indefinitely until some unrelated action causes a refetch. Backend mutation checks may still reject their writes, but the UI remains stale and misleading.

#### Impact

- Realtime state becomes dependent on which code path wins the locking race.
- The activity history is incomplete.
- Users can continue interacting with controls that appear valid but will fail at submission time.
- The issue is difficult to diagnose because the persistent state is correct while the event and audit side effects are missing.

#### Recommendation

Centralize the active-to-locked transition in one service operation that:

- performs the conditional state change;
- returns whether this call actually changed the row;
- records the activity atomically with the state change; and
- gives the caller enough information to emit exactly one realtime refresh after commit.

Use the same operation from request-time synchronization, explicit host locking, and the background deadline job.

#### Regression coverage

Add an integration test with two clients where one request is the first observer after expiry. Confirm that:

- the gathering is locked once;
- exactly one lock activity is stored;
- the second client receives a refresh event; and
- the background job does not create a duplicate transition or event.

---

### P1.3 — Post-lock rating and photo writes can race with reopening a gathering

#### Evidence

- backend/src/routes/ratings.rs:62-88 checks the gathering state before performing the rating insert or update.
- backend/src/routes/photos.rs:68-72 checks the gathering state before multipart parsing, image decoding, filesystem work, and the final database insert.
- backend/src/routes/gatherings.rs:410-500 permits a host to extend the deadline and reopen a gathering.

#### Failure scenario

1. A participant begins a rating or photo mutation while the gathering is locked.
2. The endpoint passes its initial state check.
3. The host extends the deadline, changing the gathering back to active.
4. The original request completes its database write afterward.

The photo path has an especially large race window because multipart parsing, validation, decoding, and file I/O occur between the phase check and the database insert.

#### Impact

Ratings and photos intended to be immutable or available only in the locked phase can be created or changed while the gathering is active. This violates the lifecycle rules and makes behavior timing-dependent. It can also leave a file on disk whose database semantics no longer match the gathering phase.

#### Recommendation

Make the phase predicate authoritative at commit time:

- perform a conditional database write that succeeds only if the gathering is still locked; or
- hold an appropriate transaction and lock the gathering row while validating and committing the mutation.

For photo uploads, avoid holding a database lock during expensive image processing. Stage the file first, perform a short conditional transaction, and delete the staged file if the final state check fails.

#### Regression coverage

Add deterministic concurrency tests that pause rating and photo requests after their first phase check, reopen the gathering, resume the requests, and assert that:

- the mutation is rejected;
- no rating row is changed;
- no photo row is inserted; and
- no orphaned image file remains.

---

## P2 Findings

### P2.1 — The repository's documented quality gate is currently red

#### Evidence

scripts/check.sh:6-10 runs Rust formatting, Cargo check, strict Clippy, backend tests, frontend linting, frontend builds, and Playwright tests.

Current local results:

- cargo fmt --all --check fails with formatting differences in:
  - backend/src/routes/gatherings.rs
  - backend/src/routes/locking.rs
  - backend/src/routes/photos.rs
  - backend/tests/api.rs
- strict Clippy fails because:
  - backend/src/routes/common.rs:111 contains unused ensure_gathering_editable code;
  - backend/src/routes/common.rs:336-391 places parse_uuid after a test module.
- cargo test passes 22 of 23 tests. photo_upload_enforces_the_eight_mib_file_boundary at backend/tests/api.rs:884 expects HTTP 413 but receives HTTP 400.

#### Impact

The repository cannot pass its own aggregate validation script at the reviewed revision. This weakens confidence in the release baseline and makes it harder to distinguish newly introduced failures from existing ones.

#### Recommendation

- Apply Rust formatting.
- Remove the obsolete helper or use it.
- Move the test module after all production items, or move parse_uuid before the test module.
- Decide whether an oversized multipart request should return 400 or 413, then make the route behavior, test, and API contract agree.
- Run the same check script as a required CI job.

#### Remediation update — 2026-09-14

Status: Resolved.

- Applied Rust formatting and removed the obsolete non-transactional activity helper. The production/test item ordering now satisfies strict Clippy.
- Added an explicit `PayloadTooLarge` application error and preserved Axum multipart 413 responses. Uploads larger than the eight MiB file limit now consistently return HTTP 413, and the boundary integration test covers below-limit, exact-limit, and over-limit requests.
- Added `.github/workflows/check.yml`. Pushes and pull requests now install the required toolchains and run the repository's existing `scripts/check.sh` quality gate.
- Local verification passed for Rust formatting, `cargo check`, strict workspace Clippy, all backend tests, frontend linting, the production build, and the complete Playwright suite.

---

### P2.2 — An archived active gathering is still presented as editable by the frontend

#### Evidence

- backend/src/routes/gatherings.rs:368-407 archives a gathering without necessarily setting is_locked.
- frontend/src/pages/GatheringPage.tsx:576-585 derives editability primarily from is_locked.
- frontend/src/pages/ReviewPage.tsx:156-175 also treats is_locked as the decisive lifecycle signal.

#### Impact

If a host archives a gathering while it is active, direct links can still render participant editing controls. The backend rejects those operations because the gathering is archived, but the frontend advertises actions that cannot succeed. The review screen can also report that the gathering is not ready for review even though archive status has already ended its active lifecycle.

#### Recommendation

Define a single frontend phase model using both status and is_locked, ideally based on a backend-provided canonical phase. Use it consistently for editing, review, navigation, labels, and redirects.

Add direct-link tests for archived-active gatherings on both the gathering and review pages.

#### Remediation update — 2026-09-14

Status: Resolved.

- Added a shared frontend lifecycle model that derives `draft`, `active`, `locked`, or `archived` from both `status` and `is_locked`, with archival taking precedence over stale lock flags.
- Menu, review, and host-management pages now use the shared phase rules for editability, review routing, control availability, contribution controls, and status labels.
- Archived gatherings remain available as read-only historical reviews even if they were archived directly from the active phase. Photo listing permits archived history, while new photo uploads still require the canonical locked phase.
- Added a Playwright direct-link test that archives an active gathering and verifies that its menu is non-editable, its review remains visible, and review contribution controls are unavailable.

---

### P2.3 — Dependent query failures are rendered as empty business data

#### Evidence

- frontend/src/pages/ReviewPage.tsx:34-60 starts several dependent queries.
- frontend/src/pages/ReviewPage.tsx:40-42 and :111 default missing results to empty arrays.
- frontend/src/pages/ReviewPage.tsx:255 and :300 then render empty-state content.
- frontend/src/pages/HostDashboardPage.tsx:220-233 fetches participant and activity data, while :324-326 can render empty content without distinguishing a failed request.
- frontend/src/pages/JoinGatheringPage.tsx:47-56 can display an error and the empty list state together because the empty condition is not guarded by the absence of an error.

#### Impact

A 403, 404, 500, or network failure can appear to mean that a gathering has no ratings, photos, participants, activity, or active gatherings. This hides operational failures and can lead users to make decisions based on incomplete data.

#### Recommendation

Model loading, error, and genuine empty states separately for every business-critical query. Show a retry action for recoverable failures, and avoid deriving an empty array until a request has successfully completed.

Add component or browser tests covering authorization errors, not-found responses, server errors, and network failures.

#### Remediation update — 2026-09-14

Status: Resolved.

- Review-page menu, rating, and photo queries now render independent loading and failure states. Empty-menu, no-rating, and empty-photo messages appear only after the corresponding query succeeds.
- Host-page participant and activity queries no longer convert failed responses into zero counts or empty history. Each failure has an explicit retry action.
- The active-gathering page now renders its empty state only after a successful response and exposes a retry action when loading fails.
- Added Playwright coverage for authorization failures, server failures, and aborted network requests across the review, host, and active-gathering pages. The tests verify that error and empty states cannot appear simultaneously and that retry controls issue a new request.

---

### P2.4 — Several business mutations and their activity logs are not atomic

#### Evidence

State changes and their audit records are separate operations in multiple paths, including:

- archive: backend/src/routes/gatherings.rs:377-405
- deadline update and reopening: backend/src/routes/gatherings.rs:427-498
- explicit locking: backend/src/routes/locking.rs:27-60
- automatic locking: backend/src/routes/locking.rs:85-98
- rating mutation: backend/src/routes/ratings.rs:69-99
- photo caption update and deletion: backend/src/routes/photos.rs:295-357

#### Impact

The business mutation can commit while activity insertion fails. The endpoint may then return an error even though the requested state change already happened. Retrying can create conflicts or duplicate effects, and the audit history can permanently omit important actions.

#### Recommendation

Wrap each state mutation and its required activity record in one database transaction. Publish realtime events only after a successful commit. Ensure the recorded actor is the actual authenticated principal rather than a convenient fallback.

Add fault-injection tests that force activity insertion to fail and confirm that the business mutation rolls back.

#### Remediation update — 2026-09-14

Status: Resolved for mutation/audit atomicity; principal attribution remains a schema follow-up.

- Explicit locking, deadline locking, ratings, and photo uploads now perform their state predicate, business write, and required activity insertion in one transaction.
- Gathering archival and deadline updates, including reopening, now commit the gathering mutation and all required activity records atomically.
- Photo-caption updates now commit the caption and activity record atomically.
- Photo deletion now writes a database tombstone and its activity record in one transaction. The physical file is removed after commit; failures remain queued for the periodic cleanup job, preventing a filesystem error from producing a missing audit record or a visible half-deleted photo.
- Realtime refreshes remain in the route layer and are published only after the service transaction has successfully returned.
- Fault-injection tests confirm rollback when activity insertion fails for archival, deadline updates, caption changes, and photo deletion. Existing concurrency tests cover locking, ratings, and upload/reopen races.

`activity_logs.actor_id` still references `participants`, so system-administrator actions that have no participant identity continue to be represented without an actor. Correctly unifying user and participant principals requires a separate schema migration and was not folded into this atomicity remediation.

---

### P2.5 — The administrator photo-upload UI conflicts with backend authorization

#### Evidence

- frontend/src/pages/ReviewPage.tsx:264-289 displays the upload control whenever the gathering is locked.
- backend/src/routes/gatherings.rs:293-306 uses require_gathering_access, whose participant result is required for the upload flow; a system administrator has no participant row and receives Forbidden.

#### Impact

An administrator can be shown a valid-looking upload action that the API will always reject. This is a visible contract mismatch and creates avoidable support confusion.

#### Recommendation

Choose and document one product rule:

- hide or disable participant-only photo actions for administrators; or
- explicitly authorize administrator uploads and define the ownership metadata they should receive.

Cover the chosen behavior in an administrator review-page browser test and a backend authorization test.

#### Remediation update — 2026-09-15

Status: Resolved.

- The product rule is now explicit: photo uploads are participant-only, while administrators retain caption-edit and delete controls for existing photos.
- Locked review pages hide the upload input and button for administrators and show a short explanation of the participant-only policy. Participant upload controls are unchanged.
- Added backend regression coverage confirming that an administrator upload request is rejected with HTTP 403 before multipart processing.
- Added Playwright coverage confirming that an authenticated administrator can open a locked review but cannot see the photo-upload control.

---

### P2.6 — Realtime reconnection does not reconcile state missed during disconnection

#### Evidence

frontend/src/hooks/useRealtimeRefresh.ts:52-54 resets the reconnect attempt counter when the WebSocket opens, but does not invalidate or refetch queries on successful reconnection.

#### Impact

Realtime events are nondurable. If a socket drops while ordinary network connectivity remains available, changes made during the gap are lost. Reconnecting restores only future delivery, so the current page can remain stale until another event or manual refresh occurs.

#### Recommendation

On every successful WebSocket connection, invalidate the relevant active queries or perform an explicit REST synchronization before treating the client as current. Keep event-specific invalidation for low-latency updates.

Add a browser test that makes a change while the socket is disconnected, reconnects, and verifies that the missed state is recovered without a manual reload.

#### Remediation update — 2026-09-14

Status: Resolved.

- Every successful WebSocket connection now invalidates the gathering lists, gathering details, menu items, ratings, participants, activity logs, and photos. This runs on the initial connection and every reconnection, while event-specific invalidation remains in place for low-latency updates.
- Added a Playwright scenario that deliberately closes the socket, changes a menu item through the API while the browser is disconnected, waits for reconnection, and confirms that the missed state appears without a manual reload.

---

### P2.7 — The active-gathering list has no complete realtime consistency strategy

#### Evidence

- frontend/src/pages/JoinGatheringPage.tsx:22-25 uses the activeGatherings query key.
- frontend/src/hooks/useRealtimeRefresh.ts:79-98 does not invalidate that key.
- backend/src/realtime.rs:51-65 filters gathering events according to current access, so a newly created gathering may not generate a usable event for an authenticated user who has not joined it.

#### Impact

The join page can remain stale after gatherings are created, locked, or archived. Merely adding activeGatherings to the existing event invalidation list would still not solve creation visibility for users who are not yet participants.

#### Recommendation

Define a safe list-refresh mechanism. Options include:

- a generic active-list-changed event that contains no restricted gathering data;
- short polling while the join page is visible; or
- reliable refetch-on-focus plus a bounded refresh interval.

Test creation, locking, expiry, and archival while another user is viewing the join page.

#### Remediation update — 2026-09-15

Status: Resolved.

- Added an authenticated `active_gatherings_changed` WebSocket event with no gathering identifier or restricted payload. Successful mutations that change active-list membership, ordering, or displayed counts publish it only after commit.
- Explicit creation, locking, deadline updates, request-triggered expiry, archival, participant joins, and menu-item changes now invalidate the active list in connected clients. The background expiry job emits one global list event per non-empty batch.
- The Join page also refetches on window focus and every 30 seconds while visible, providing bounded reconciliation for missed events and time-based expiry that has not yet been persisted by a request or background scan.
- Added backend coverage proving that create, lock, request-triggered expiry, and archive emit metadata-free list events, plus Playwright coverage showing another user's open Join page add and remove cards for those transitions without manual reload.

---

### P2.8 — A transient startup failure from /me erases a valid local session

#### Evidence

frontend/src/App.tsx:95-109 clears authentication state for every error returned by the startup identity request.

#### Impact

A temporary network problem or backend 5xx response logs the user out locally even when the token remains valid. This converts a recoverable availability failure into an authentication failure and can interrupt active work.

#### Recommendation

Clear the stored session only for definitive authentication failures such as HTTP 401. Preserve the token for network and server errors, display an offline or retry state, and retry with a bounded policy.

Add tests for 401, 500, timeout, and offline startup behavior.

#### Remediation update — 2026-09-15

Status: Resolved.

- Startup session validation now clears saved authentication only when `/me` returns HTTP 401. Authorization, server, and network failures preserve the stored token and user state.
- Transient validation failures retry with bounded one-, two-, and four-second delays. After the retry budget is exhausted, the application exits the blocking startup state and presents a recovery banner with a manual retry action.
- Added isolated Playwright coverage proving that a 401 removes the saved session while HTTP 500 and offline requests preserve it and expose recovery controls.

---

### P2.9 — Password update paths trim whitespace, while login verifies the exact input

#### Evidence

- backend/src/services/auth_service.rs:242-247 trims a password during one update flow.
- backend/src/services/auth_service.rs:340-345 applies the same behavior in the member update flow.
- backend/src/services/auth_service.rs:70 and the password verification path use the login input as supplied.

#### Impact

A user who intentionally enters leading or trailing spaces can have a different password stored from the one they typed. A later login with the exact original input fails, and the UI provides no indication that normalization occurred.

#### Recommendation

Either preserve passwords exactly or reject leading and trailing whitespace with an explicit validation message. Do not silently normalize secret material.

Add round-trip tests for spaces and other valid boundary characters.

#### Remediation update — 2026-09-15

Status: Resolved.

- Passwords are now preserved exactly. Account and administrator-managed member updates no longer trim secret input before length validation or Argon2 hashing.
- An empty password field continues to mean “leave the password unchanged”; any non-empty value of sufficient length, including intentional leading or trailing spaces, is stored byte-for-byte. Display names remain trimmed as non-secret presentation data.
- Added service-level round-trip tests for both update paths. Each test confirms that login succeeds with the exact whitespace-bearing password and fails when the boundary spaces are removed.

---

### P2.10 — CPU- and memory-intensive work runs directly on asynchronous request workers

#### Evidence

- backend/src/routes/photos.rs:111-120 fully decodes image content before validating dimensions, allowing compressed inputs to expand substantially in memory.
- backend/src/services/auth_service.rs:745-750 performs password hashing from asynchronous authentication and account-management paths.
- backend/src/routes/auth.rs:52-57 and backend/src/services/auth_service.rs:94 expose registration without an evident endpoint-specific throttle.

#### Impact

Concurrent image uploads and password operations can occupy asynchronous executor threads, increase tail latency, and amplify denial-of-service pressure. An image below the encoded byte limit can still require a much larger decoded allocation.

#### Recommendation

- Inspect image metadata and enforce pixel and allocation limits before full decoding.
- Perform decoding and password hashing in a bounded blocking pool.
- Apply rate limits to registration and other expensive unauthenticated authentication paths.
- Add concurrency and resource-bound tests for large images and repeated account operations.

#### Remediation update — 2026-09-14

Status: Resolved for the identified request-worker and resource-exhaustion paths.

- Image validation now inspects dimensions before full decoding and rejects zero-sized images, dimensions above 12,000 pixels, or images above a 24-megapixel decoded-pixel budget.
- Full image validation runs through `spawn_blocking` behind a two-permit semaphore. The owned permit remains attached to the blocking task even if the requesting future is cancelled.
- Argon2 hashing and verification run through `spawn_blocking` behind a four-permit semaphore across login, registration, administrator credential reconciliation, and password-update paths.
- Registration has a dedicated in-memory limiter with a 20-attempt per-client window and a 120-attempt global window per minute. The global budget limits bypass attempts that rotate forwarded client identifiers.
- Unit and API coverage now exercise image-dimension boundaries, the registration client/global budgets, repeated endpoint attempts, and the encoded eight MiB upload boundary. The complete backend and browser suites pass with these controls enabled.

---

### P2.11 — Rating summaries are readable outside the locked phase

#### Evidence

backend/src/routes/ratings.rs:12-38 verifies that the gathering exists and that the caller can access it, but does not require the gathering to be locked before returning rating summaries.

#### Impact

The documented lifecycle describes ratings as a post-lock activity. If a gathering is active, or is reopened after ratings have already been submitted, participants can observe results that may influence later choices and ratings.

#### Recommendation

Enforce the locked-phase rule in the endpoint, or explicitly revise the product contract if live summaries are intended. Define what should happen to existing ratings when a host reopens a gathering.

Add tests for active, locked, reopened, and archived states.

#### Remediation update — 2026-09-15

Status: Resolved.

- Rating-summary reads now check the gathering lifecycle and fetch the summaries within one database transaction.
- Summaries are visible while a gathering is locked and remain visible in its archived historical review. Active and draft gatherings are rejected.
- Reopening a gathering preserves existing ratings but hides their summaries until the gathering is locked or archived again, preventing prior results from influencing renewed menu editing.
- The review page requests archived summaries in read-only mode, while rating mutations remain available only during the locked phase.
- Added service-level regression coverage for draft, active, locked, reopened, and archived transitions, including preservation and restored visibility of an existing rating.

---

### P2.12 — Invite-code allocation uses a check-then-insert sequence

#### Evidence

- backend/src/routes/common.rs:280-303 checks whether a generated invite code appears available.
- backend/src/routes/gatherings.rs:41 performs that check before the insertion transaction begins at :43.

#### Impact

Two concurrent gathering creations can select the same apparently available code. The unique constraint prevents duplicate data, but one request can surface an internal database error instead of transparently generating another code.

#### Recommendation

Treat the unique constraint as the authority: attempt the insert, detect an invite-code conflict, generate a new code, and retry within a bounded loop. The username allocation path can serve as a model.

Add a concurrency test that forces identical candidate codes.

#### Remediation update — 2026-09-15

Status: Resolved.

- Removed the availability query and made the `gatherings.invite_code` unique constraint authoritative.
- Gathering creation now attempts at most five deterministic candidates. Only a unique violation for the invite-code column triggers an explicit rollback and retry; unrelated database failures propagate immediately, and exhaustion returns HTTP 409 semantics through `AppError::Conflict`.
- Each attempt keeps the gathering, host participant, and creation activity in one transaction, so a failed candidate cannot leave partial creation state.
- Added deterministic coverage for a pre-existing candidate conflict and concurrent same-title creation. Concurrent requests complete with distinct base and suffixed invite codes.

---

### P2.13 — Dialog and keyboard accessibility is incomplete

#### Evidence

The authentication modal, dish editor, conflict dialog, delete confirmations, and host-management modal do not consistently provide:

- focus trapping;
- Escape-key dismissal;
- focus restoration;
- inert or otherwise inaccessible background content; and
- complete accessible naming.

frontend/src/pages/HostDashboardPage.tsx:565-580 includes a modal without a corresponding aria-labelledby relationship.

The gathering cards in frontend/src/pages/HostDashboardPage.tsx:58-96 use a link-like interactive container that also contains a Delete button. Keyboard events from the nested button can bubble to the parent interaction and trigger navigation.

#### Impact

Keyboard and assistive-technology users can lose focus context, move behind an open dialog, or accidentally navigate while attempting a nested action.

#### Recommendation

Adopt a shared accessible dialog primitive that handles focus, Escape, labelling, focus restoration, and background isolation. Avoid nesting an interactive button inside another link-like interactive region; use separate semantic controls.

Add keyboard-only and automated accessibility coverage for all dialogs and gathering-card actions.

#### Remediation update — 2026-09-15

Status: Resolved.

- Added a shared portal-based dialog primitive with accessible labelling, initial focus, Tab and Shift+Tab containment, topmost-dialog Escape handling, focus restoration, and `inert`/`aria-hidden` background isolation. Nested dialogs restore focus to the underlying dialog when the original control is no longer focusable.
- Migrated authentication, participant join, dish editor, edit-conflict, host-management, archive-confirmation, menu-deletion, and photo-deletion dialogs to the shared behavior. Mandatory authentication and participant-join dialogs remain intentionally non-dismissible.
- Replaced the menu card's link-like interactive container with a semantic link and a separate administrator Delete button, preventing nested keyboard actions from triggering navigation. This card was in `frontend/src/pages/MenusPage.tsx`; the original evidence location above incorrectly named `HostDashboardPage.tsx`.
- Added Playwright keyboard coverage for dialog naming, initial focus, forward and reverse focus wrapping, Escape behavior, background isolation, focus restoration, nested-dialog fallback, and independent card navigation/deletion controls.

---

## P3 Findings

### P3.1 — Missing or malformed bearer credentials return 403 instead of the documented 401

#### Evidence

- backend/src/auth.rs:110-117 maps missing or malformed bearer input to Forbidden.
- Similar route-level extraction occurs in backend/src/routes/gatherings.rs:430-445 and backend/src/routes/chefs.rs:44-58.
- frontend/src/api/client.ts:16-22 performs session-expiry handling only for HTTP 401.

#### Impact

Authentication failures are reported as authorization failures, API behavior diverges from its documentation, and frontend session handling becomes inconsistent.

#### Recommendation

Use one shared bearer-token extractor:

- return 401 for missing, malformed, expired, or invalid credentials;
- return 403 only for an authenticated principal lacking permission.

Add route-wide contract tests for both cases.

---

### P3.2 — Playwright uses fixed ports, a fixed database path, and existing-server reuse

#### Evidence

playwright.config.ts:12-27 configures fixed local service locations and permits reuse of an existing server.

#### Impact

Parallel runs can interfere with one another, stale processes can make tests exercise the wrong build, and persistent state can leak across runs.

#### Recommendation

Allocate isolated ports, database files, and resource directories per run. Disable existing-server reuse in CI, and guarantee teardown and artifact collection after failures.

---

### P3.3 — A custom backend port is not propagated to the Vite proxy

#### Evidence

- scripts/dev.sh:7-9 supports configuring the backend port.
- backend/src/main.rs:7-8 reads the backend port.
- frontend/vite.config.ts:8-14 proxies API traffic to a hard-coded port 8080 target.

#### Impact

Starting the backend on a custom port can leave the frontend dev server proxying to the wrong address.

#### Recommendation

Pass a single backend-origin environment variable into both startup scripts and Vite proxy configuration. Add a development smoke test using a non-default port.

---

### P3.4 — Prototype pages and mock data remain in the compiled frontend source

#### Evidence

frontend/src/pages/InviteLandingPage.tsx and its associated mock-gathering data remain in the project but are not part of the active routing in frontend/src/App.tsx.

#### Impact

Dead prototypes increase search noise, can drift from current UI contracts, and may accidentally be imported or shipped later without maintained coverage.

#### Recommendation

Remove the prototype and mock data, or deliberately route, document, and test them if they are intended to remain part of the product.

---

### P3.5 — Documentation contains stale test counts and pipeline descriptions

#### Evidence

- docs/DEVELOPMENT_PLAN.md:46 describes 15 backend integration tests and 4 Playwright tests.
- The reviewed repository contains 19 backend integration tests, 4 backend unit tests, and 8 Playwright tests.
- README.md:477-483 describes only a subset of the checks now run by scripts/check.sh.
- Some design documentation still describes an earlier implementation baseline.

#### Impact

Contributors cannot rely on the documentation to understand the current validation surface or estimate the expected test suite.

#### Recommendation

Update test counts, the check-pipeline description, and implementation-status sections whenever validation coverage changes. Prefer describing categories of tests where exact counts are likely to become stale.

---

### P3.6 — Expired authentication sessions are deleted only opportunistically

#### Evidence

- backend/src/services/auth_service.rs:398-425 removes an expired session when that exact token is presented.
- backend/src/main.rs:76-79 periodically cleans up WebSocket tickets, but there is no equivalent periodic cleanup shown for expired authentication sessions.

#### Impact

Unused expired sessions can accumulate indefinitely in a long-running installation, increasing table and index size.

#### Recommendation

Add bounded periodic cleanup for expired authentication sessions and ensure the expiry column is indexed appropriately. Cleanup should be observable and should avoid long write locks.

---

## Accepted or Product-Dependent Boundaries

The following behaviors were not classified as defects in this review because they appear to be intentional MVP or product-policy choices. They should remain explicit in documentation and threat modelling:

- authenticated users can discover active gatherings and their invite codes;
- joining by gathering identifier or invite code is not universally restricted by lifecycle phase;
- participants own photo uploads, while administrator behavior is primarily metadata-oriented;
- bearer tokens are stored in browser local storage;
- session tokens are persisted in a directly usable form.

If the deployment threat model changes, especially for an internet-facing or multi-tenant deployment, these decisions should be reviewed again.

## Validation Results

| Check | Result | Notes |
| --- | --- | --- |
| Frontend ESLint | Pass | No lint errors |
| Frontend application TypeScript check | Pass | npx tsc --noEmit |
| Frontend Node/config TypeScript check | Pass | npx tsc --noEmit |
| Frontend production build | Pass | Vite build completed successfully |
| cargo check | Pass with warning | Unused ensure_gathering_editable helper |
| cargo fmt --all --check | Fail | Five formatting differences across four files |
| Strict Clippy | Fail | Dead code and items-after-test-module findings |
| Backend unit tests | 4/4 pass | All unit tests pass |
| Backend integration tests | 18/19 pass | 8 MiB upload-boundary test expects 413 but receives 400 |
| Total backend tests | 22/23 pass | One integration failure |
| Playwright end-to-end tests | 8/8 pass | Primary browser journeys pass |

The Playwright run produced WebSocket teardown noise from the Vite development server, including EPIPE messages, after the tests completed. This did not cause an end-to-end test failure, but cleaner server lifecycle handling would make test output easier to interpret.

## Recommended Remediation Order

1. Revoke existing administrator sessions when administrator credentials rotate.
2. Unify all gathering-lock transitions so state, activity, and realtime effects are consistent.
3. Make post-lock rating and photo writes conditional on the phase at commit time.
4. Restore a green repository quality gate.
5. Establish one canonical gathering phase model across backend and frontend.
6. Make business mutations and their activity records atomic.
7. Separate query errors from genuine empty states.
8. Reconcile state on realtime reconnection and refresh the active-gathering list reliably.
9. Harden expensive image and password operations against resource exhaustion.
10. Resolve the remaining authorization, accessibility, test-isolation, configuration, cleanup, and documentation issues.
