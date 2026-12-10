# Pods (mobile)

Community pods with channels and realtime chat. Replaces the Pods tab placeholder.

## Layout
- `api/` — wire types (mirror `backend/src/features/pods/dto.rs`) and `podsApi` REST client.
- `realtime/` — `PodsSocket` (reconnect, backoff+jitter, fresh token per attempt), `PodsRealtimeProvider` (ref-counted lease).
- `chat/` — pure reducers (`messageList`: merge/dedupe, optimistic `local:<nonce>`, tombstones, reactions) and `mentions`.
- `hooks/` — `usePods` (queries/mutations, `podKeys`), `useChannelChat` (history, live frames, catch-up via `changes?since=`, send/retry, edit/delete/react, typing, mark-read).
- `screens/` — Pods (My pods / Discover), CreatePod, JoinPod (invite code), Pod, Chat, Members (moderation), Settings (admin).
- `policy.ts` — moderation hierarchy; `channelName.ts`, `invite.ts`, `unread.ts` — input normalisers.

## Endpoints used
All in the backend design doc table (`/pods`, `/pods/mine`, `/pods/discover`, `/pods/join`, `/pods/{id}[/join|/leave|/members|/bans|/channels|/invite/rotate]`, `/pods/channels/{cid}[/messages|/changes|/read]`, `/pods/messages/{mid}[/reactions/{emoji}]`, `WS /pods/ws?token=`).

## Tests
`cd mobile && npx jest src/features/pods src/test/journeys/podsJourney --forceExit` and `npx tsc --noEmit`.
HTTP is mocked with `src/test/mockHttp.ts`; sockets with `src/test/fakeWebSocket.ts`; fixtures in `src/test/fixtures/pods.ts`.

## Known gaps
Pod icon upload; presence frames are not applied to the member list; no push notifications.
