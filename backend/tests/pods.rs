//! End-to-end tests of the pods REST API against the real router and a real
//! Postgres (private schema per test). WebSocket tests: `tests/pods_ws.rs`.
//!
//! Run with: `cargo test --test pods`

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use common::harness::E2e;
use common::pods::{channel_row, create_pod, history, id, join_invite, react, say, send, PodWorld};

fn items(v: &Value) -> &Vec<Value> {
    v["items"]
        .as_array()
        .unwrap_or_else(|| panic!("no items: {v}"))
}

fn err_code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_default()
}

// ------------------------------------------------------------------ pods --

#[tokio::test]
async fn create_pod_makes_the_owner_and_a_general_channel() {
    let e = E2e::bare().await;
    let ava = e.signup(&E2e::username("ava")).await;

    let pod = create_pod(&e, &ava, "  Film Club 🎬 ", "public").await;
    assert_eq!(pod["name"], "Film Club 🎬");
    assert_eq!(pod["visibility"], "public");
    assert_eq!(pod["my_role"], "owner");
    assert_eq!(pod["member_count"], 1);
    assert_eq!(pod["owner_id"], ava.id.to_string());
    assert_eq!(pod["invite_code"].as_str().unwrap().len(), 10);
    assert!(pod["icon_url"].is_null());

    let chans = e
        .get_ok(&format!("/api/v1/pods/{}/channels", id(&pod)), ava.auth())
        .await;
    let chans = items(&chans);
    assert_eq!(chans.len(), 1);
    assert_eq!(chans[0]["name"], "general");
    assert_eq!(chans[0]["kind"], "text");
    assert_eq!(chans[0]["unread_count"], 0);
    e.finish().await;
}

#[tokio::test]
async fn create_pod_rejects_bad_input_and_anonymous_callers() {
    let e = E2e::bare().await;
    let ava = e.signup(&E2e::username("ava")).await;
    for body in [
        json!({ "name": "" }),
        json!({ "name": "   " }),
        json!({ "name": "x".repeat(51) }),
        json!({ "name": "ok", "description": "d".repeat(501) }),
        json!({ "name": "bell\u{0007}" }),
    ] {
        let (status, res) = e.post("/api/v1/pods", ava.auth(), body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {res}");
    }
    let (status, _) = e
        .post(
            "/api/v1/pods",
            ava.auth(),
            json!({ "name": "ok", "visibility": "secret" }),
        )
        .await;
    assert!(status.is_client_error());
    let (status, _) = e.post("/api/v1/pods", None, json!({ "name": "ok" })).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = e
        .post("/api/v1/pods", Some("not-a-jwt"), json!({ "name": "ok" }))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    e.finish().await;
}

#[tokio::test]
async fn a_user_may_own_at_most_25_pods() {
    let e = E2e::bare().await;
    let ava = e.signup(&E2e::username("ava")).await;
    for i in 0..25 {
        create_pod(&e, &ava, &format!("pod {i}"), "private").await;
    }
    let (status, res) = e
        .post("/api/v1/pods", ava.auth(), json!({ "name": "one more" }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{res}");
    e.finish().await;
}

#[tokio::test]
async fn mine_and_discover_list_the_right_pods_with_paging() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let other = create_pod(&e, &w.outsider, "Knitting Circle", "public").await;
    create_pod(&e, &w.outsider, "Secret Knitting", "private").await;

    let mine = e.get_ok("/api/v1/pods/mine", w.member.auth()).await;
    let names: Vec<_> = items(&mine).iter().map(|p| p["id"].clone()).collect();
    assert_eq!(names, vec![json!(w.pod.to_string())]);
    assert_eq!(items(&mine)[0]["my_role"], "member");

    let owner_mine = e.get_ok("/api/v1/pods/mine?limit=1", w.owner.auth()).await;
    assert_eq!(items(&owner_mine).len(), 1);
    let cursor = owner_mine["next_cursor"].as_str().expect("second page");
    let page2 = e
        .get_ok(
            &format!("/api/v1/pods/mine?limit=1&cursor={cursor}"),
            w.owner.auth(),
        )
        .await;
    assert_eq!(items(&page2).len(), 1);
    assert_ne!(items(&page2)[0]["id"], items(&owner_mine)[0]["id"]);
    assert!(page2["next_cursor"].is_null());

    let disc = e.get_ok("/api/v1/pods/discover", w.member.auth()).await;
    let found: Vec<Uuid> = items(&disc).iter().map(id).collect();
    assert!(found.contains(&w.pod) && found.contains(&id(&other)));
    assert!(
        !found.contains(&w.private_pod),
        "private pods are never discoverable"
    );
    assert_eq!(found.len(), 2);
    let mine_entry = items(&disc).iter().find(|p| id(p) == w.pod).unwrap();
    assert_eq!(mine_entry["is_member"], true);
    assert!(
        mine_entry["invite_code"].is_null(),
        "discover never leaks codes"
    );
    let other_entry = items(&disc).iter().find(|p| id(p) == id(&other)).unwrap();
    assert_eq!(other_entry["is_member"], false);

    let q = e
        .get_ok("/api/v1/pods/discover?q=KNIT", w.member.auth())
        .await;
    assert_eq!(
        items(&q).iter().map(id).collect::<Vec<_>>(),
        vec![id(&other)]
    );
    let q = e
        .get_ok("/api/v1/pods/discover?q=%25", w.member.auth())
        .await;
    assert!(items(&q).is_empty(), "LIKE wildcards are escaped");
    let (status, _) = e
        .get(
            &format!("/api/v1/pods/discover?q={}", "q".repeat(51)),
            w.member.auth(),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = e
        .get("/api/v1/pods/mine?cursor=garbage", w.member.auth())
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    e.finish().await;
}

#[tokio::test]
async fn pod_details_respect_visibility_and_membership() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;

    let as_out = e
        .get_ok(&format!("/api/v1/pods/{}", w.pod), w.outsider.auth())
        .await;
    assert!(as_out["my_role"].is_null());
    assert!(as_out["invite_code"].is_null());
    assert_eq!(as_out["member_count"], 3);
    // Public preview: channel list yes, messages no.
    let (status, _) = e
        .get(
            &format!("/api/v1/pods/{}/channels", w.pod),
            w.outsider.auth(),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = e
        .get(
            &format!("/api/v1/pods/channels/{}/messages", w.general),
            w.outsider.auth(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let as_mem = e
        .get_ok(&format!("/api/v1/pods/{}", w.pod), w.member.auth())
        .await;
    assert_eq!(
        as_mem["invite_code"],
        w.invite.as_str(),
        "members may invite"
    );

    for uri in [
        format!("/api/v1/pods/{}", w.private_pod),
        format!("/api/v1/pods/{}/channels", w.private_pod),
        format!("/api/v1/pods/{}/members", w.private_pod),
        format!("/api/v1/pods/{}", Uuid::new_v4()),
    ] {
        let (status, _) = e.get(&uri, w.outsider.auth()).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
    e.finish().await;
}

#[tokio::test]
async fn joining_by_id_and_invite_with_rotation() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;

    let (status, res) = e
        .post(
            &format!("/api/v1/pods/{}/join", w.private_pod),
            w.outsider.auth(),
            json!({}),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "private pods need the invite: {res}"
    );

    let (status, pod) = e
        .post(
            &format!("/api/v1/pods/{}/join", w.pod),
            w.outsider.auth(),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pod}");
    assert_eq!(pod["my_role"], "member");
    assert_eq!(pod["member_count"], 4);
    // Idempotent.
    let (status, pod) = e
        .post(
            &format!("/api/v1/pods/{}/join", w.pod),
            w.outsider.auth(),
            json!({}),
        )
        .await;
    assert_eq!(
        (status, pod["member_count"].clone()),
        (StatusCode::OK, json!(4))
    );
    // Joining again never demotes.
    let (_, pod) = join_invite(&e, &w.owner, &w.invite).await;
    assert_eq!(pod["my_role"], "owner");

    let (status, pod) = join_invite(
        &e,
        &w.outsider,
        &format!("  {}  ", w.private_invite.to_lowercase()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{pod}");
    assert_eq!(id(&pod), w.private_pod);

    for bad in ["", "nope", "ABCDEFGHJK", &"Z".repeat(300)] {
        let (status, _) = join_invite(&e, &w.member, bad).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{bad:?}");
    }

    // Only admins rotate; the old code stops working at once.
    let (status, _) = e
        .post(
            &format!("/api/v1/pods/{}/invite/rotate", w.pod),
            w.member.auth(),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, rotated) = e
        .post(
            &format!("/api/v1/pods/{}/invite/rotate", w.pod),
            w.admin.auth(),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{rotated}");
    let new_code = rotated["invite_code"].as_str().unwrap().to_string();
    assert_ne!(new_code, w.invite);
    let late = e.signup(&E2e::username("late")).await;
    let (status, _) = join_invite(&e, &late, &w.invite).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = join_invite(&e, &late, &new_code).await;
    assert_eq!(status, StatusCode::OK);
    e.finish().await;
}

#[tokio::test]
async fn concurrent_joins_and_sends_stay_consistent() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let joins = (0..8).map(|_| join_invite(&e, &w.outsider, &w.invite));
    for (status, body) in futures_util::future::join_all(joins).await {
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let pod = e
        .get_ok(&format!("/api/v1/pods/{}", w.pod), w.owner.auth())
        .await;
    assert_eq!(pod["member_count"], 4);

    let sends = [&w.owner, &w.admin, &w.member, &w.outsider]
        .into_iter()
        .enumerate()
        .map(|(i, who)| send(&e, who, w.general, json!({ "body": format!("hello {i}") })));
    for (status, body) in futures_util::future::join_all(sends).await {
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    // The same nonce raced from one client yields exactly one message.
    let same = (0..6).map(|_| {
        send(
            &e,
            &w.member,
            w.general,
            json!({ "body": "once", "client_nonce": "n-1" }),
        )
    });
    let results = futures_util::future::join_all(same).await;
    let ids: std::collections::HashSet<Uuid> = results
        .iter()
        .map(|(status, m)| {
            assert!(status.is_success(), "{m}");
            id(m)
        })
        .collect();
    assert_eq!(ids.len(), 1);
    let h = history(&e, &w.owner, w.general, "?limit=50").await;
    assert_eq!(items(&h).len(), 5);
    e.finish().await;
}

#[tokio::test]
async fn leaving_and_owner_rules() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (status, _) = e
        .post(
            &format!("/api/v1/pods/{}/leave", w.pod),
            w.member.auth(),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = e
        .get(
            &format!("/api/v1/pods/channels/{}/messages", w.general),
            w.member.auth(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "no longer a member");
    let (status, _) = e
        .post(
            &format!("/api/v1/pods/{}/leave", w.pod),
            w.member.auth(),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "already left");
    let (status, res) = e
        .post(
            &format!("/api/v1/pods/{}/leave", w.pod),
            w.owner.auth(),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{res}");
    e.finish().await;
}

#[tokio::test]
async fn editing_and_deleting_a_pod() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let uri = format!("/api/v1/pods/{}", w.pod);

    let (status, _) = e
        .call(
            Method::PATCH,
            &uri,
            w.member.auth(),
            Some(json!({ "name": "Mine now" })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, pod) = e
        .call(
            Method::PATCH,
            &uri,
            w.admin.auth(),
            Some(json!({ "name": " Renamed ", "description": "new", "visibility": "private" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pod}");
    assert_eq!(
        (pod["name"].as_str(), pod["visibility"].as_str()),
        (Some("Renamed"), Some("private"))
    );
    let (status, _) = e.get(&uri, w.outsider.auth()).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "now private");

    // Icons: presigned upload under the pod's prefix; foreign keys rejected.
    let (status, up) = e
        .post(
            &format!("{uri}/icon-upload"),
            w.admin.auth(),
            json!({ "content_type": "image/png" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{up}");
    let key = up["key"].as_str().unwrap().to_string();
    assert!(key.starts_with(&format!("pods/{}/icon/", w.pod)), "{key}");
    let (status, _) = e
        .post(
            &format!("{uri}/icon-upload"),
            w.admin.auth(),
            json!({ "content_type": "image/gif" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, pod) = e
        .call(
            Method::PATCH,
            &uri,
            w.admin.auth(),
            Some(json!({ "icon_key": key })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(pod["icon_url"].as_str().unwrap().ends_with(&key));
    let (status, _) = e
        .call(
            Method::PATCH,
            &uri,
            w.admin.auth(),
            Some(json!({ "icon_key": format!("pods/{}/icon/x.png", w.private_pod) })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = e.call(Method::DELETE, &uri, w.admin.auth(), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "only the owner deletes");
    let (status, _) = e.call(Method::DELETE, &uri, w.owner.auth(), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = e.get(&uri, w.owner.auth()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&e, &w.member, w.general, json!({ "body": "anyone?" })).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "channels went with the pod");
    e.finish().await;
}

// -------------------------------------------------------------- channels --

#[tokio::test]
async fn channel_management_is_for_admins() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let uri = format!("/api/v1/pods/{}/channels", w.pod);

    let (status, _) = e
        .post(&uri, w.member.auth(), json!({ "name": "mine" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, ch) = e
        .post(&uri, w.admin.auth(), json!({ "name": "Gear Talk" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{ch}");
    assert_eq!(
        (ch["name"].as_str(), ch["kind"].as_str()),
        (Some("gear-talk"), Some("text"))
    );
    let (status, _) = e
        .post(&uri, w.admin.auth(), json!({ "name": "GEAR   talk" }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "names are unique per pod");
    for bad in [
        json!({ "name": "" }),
        json!({ "name": "🎉" }),
        json!({ "name": "x".repeat(33) }),
    ] {
        let (status, _) = e.post(&uri, w.admin.auth(), bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }

    let ch_uri = format!("/api/v1/pods/channels/{}", id(&ch));
    let (status, renamed) = e
        .call(
            Method::PATCH,
            &ch_uri,
            w.admin.auth(),
            Some(json!({ "name": "cameras" })),
        )
        .await;
    assert_eq!(
        (status, renamed["name"].as_str()),
        (StatusCode::OK, Some("cameras"))
    );
    let (status, _) = e
        .call(
            Method::PATCH,
            &ch_uri,
            w.admin.auth(),
            Some(json!({ "name": "general" })),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = e.call(Method::DELETE, &ch_uri, w.member.auth(), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = e.call(Method::DELETE, &ch_uri, w.admin.auth(), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // A pod keeps at least one channel.
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/pods/channels/{}", w.announcements),
            w.owner.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, res) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/pods/channels/{}", w.general),
            w.owner.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{res}");
    // Outsiders cannot touch channels of pods they are not in.
    let (status, _) = e
        .call(
            Method::PATCH,
            &format!("/api/v1/pods/channels/{}", w.general),
            w.outsider.auth(),
            Some(json!({ "name": "pwned" })),
        )
        .await;
    assert!(status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn announcement_channels_are_admin_post_only() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (status, res) = send(&e, &w.member, w.announcements, json!({ "body": "hi all" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{res}");
    say(&e, &w.admin, w.announcements, "Weekly theme: reflections").await;
    say(&e, &w.owner, w.announcements, "Welcome!").await;
    let h = history(&e, &w.member, w.announcements, "").await;
    assert_eq!(items(&h).len(), 2, "members can read announcements");
    e.finish().await;
}

// -------------------------------------------------------------- messages --

#[tokio::test]
async fn sending_and_paging_history() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let m = say(&e, &w.member, w.general, "  こんにちは 👋🏽  ").await;
    assert_eq!(m["body"], "こんにちは 👋🏽");
    assert_eq!(m["author"]["username"], w.member.username.as_str());
    assert_eq!(m["channel_id"], w.general.to_string());
    assert_eq!(m["pod_id"], w.pod.to_string());
    assert_eq!(m["deleted"], false);
    assert!(m["edited_at"].is_null() && m["reply_to"].is_null());
    assert_eq!(m["reactions"], json!([]));

    for i in 0..4 {
        say(&e, &w.owner, w.general, &format!("msg {i}")).await;
    }
    let p1 = history(&e, &w.admin, w.general, "?limit=2").await;
    let bodies: Vec<_> = items(&p1).iter().map(|m| m["body"].clone()).collect();
    assert_eq!(bodies, vec![json!("msg 3"), json!("msg 2")], "newest first");
    let cur = p1["next_cursor"].as_str().unwrap();
    let p2 = history(&e, &w.admin, w.general, &format!("?limit=2&cursor={cur}")).await;
    let cur = p2["next_cursor"].as_str().unwrap();
    let p3 = history(&e, &w.admin, w.general, &format!("?limit=2&cursor={cur}")).await;
    assert_eq!(items(&p3).len(), 1);
    assert_eq!(items(&p3)[0]["body"], "こんにちは 👋🏽");
    assert!(p3["next_cursor"].is_null());

    let max = "🙂".repeat(4_000);
    assert_eq!(
        say(&e, &w.member, w.general, &max).await["body"],
        max.as_str()
    );
    for bad in [
        json!({ "body": "" }),
        json!({ "body": " \n " }),
        json!({ "body": "a".repeat(4_001) }),
        json!({ "body": "x", "client_nonce": "has space" }),
    ] {
        let (status, res) = send(&e, &w.member, w.general, bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{res}");
    }
    let (status, _) = send(&e, &w.outsider, w.general, json!({ "body": "let me in" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(&e, &w.member, Uuid::new_v4(), json!({ "body": "void" })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn nonce_retries_return_the_original_message() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let body = json!({ "body": "optimistic", "client_nonce": "abc-1" });
    let (s1, m1) = send(&e, &w.member, w.general, body.clone()).await;
    let (s2, m2) = send(&e, &w.member, w.general, body).await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK));
    assert_eq!(id(&m1), id(&m2));
    assert_eq!(m1["client_nonce"], "abc-1");
    // Another user may use the same nonce string.
    let (s3, m3) = send(
        &e,
        &w.admin,
        w.general,
        json!({ "body": "x", "client_nonce": "abc-1" }),
    )
    .await;
    assert_eq!(s3, StatusCode::CREATED);
    assert_ne!(id(&m3), id(&m1));
    e.finish().await;
}

#[tokio::test]
async fn replies_point_at_messages_of_the_same_channel() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let parent = say(
        &e,
        &w.owner,
        w.general,
        &format!("long {}", "p".repeat(300)),
    )
    .await;
    let (status, reply) = send(
        &e,
        &w.member,
        w.general,
        json!({ "body": "agreed", "reply_to_id": id(&parent) }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reply}");
    assert_eq!(reply["reply_to"]["id"], parent["id"]);
    assert_eq!(
        reply["reply_to"]["author_username"],
        w.owner.username.as_str()
    );
    assert_eq!(reply["reply_to"]["deleted"], false);
    assert!(
        reply["reply_to"]["body_preview"]
            .as_str()
            .unwrap()
            .chars()
            .count()
            <= 100
    );

    let ann = say(&e, &w.owner, w.announcements, "elsewhere").await;
    let (status, _) = send(
        &e,
        &w.member,
        w.general,
        json!({ "body": "x", "reply_to_id": id(&ann) }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "cross-channel reply");
    let (status, _) = send(
        &e,
        &w.member,
        w.general,
        json!({ "body": "x", "reply_to_id": Uuid::new_v4() }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Parent deleted afterwards: the reply shows a tombstone.
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/pods/messages/{}", id(&parent)),
            w.owner.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let h = history(&e, &w.member, w.general, "").await;
    let r = items(&h).iter().find(|m| id(m) == id(&reply)).unwrap();
    assert_eq!(r["reply_to"]["deleted"], true);
    assert_eq!(r["reply_to"]["body_preview"], "");
    let (status, _) = send(
        &e,
        &w.member,
        w.general,
        json!({ "body": "x", "reply_to_id": id(&parent) }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "cannot reply to a deleted message"
    );
    e.finish().await;
}

#[tokio::test]
async fn edit_is_author_only_and_delete_is_author_or_admin() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let m = say(&e, &w.member, w.general, "typo hree").await;
    let uri = format!("/api/v1/pods/messages/{}", id(&m));

    let (status, edited) = e
        .call(
            Method::PATCH,
            &uri,
            w.member.auth(),
            Some(json!({ "body": "typo here" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["body"], "typo here");
    assert!(edited["edited_at"].is_string());
    for who in [&w.admin, &w.owner, &w.outsider] {
        let (status, _) = e
            .call(
                Method::PATCH,
                &uri,
                who.auth(),
                Some(json!({ "body": "hijack" })),
            )
            .await;
        assert!(status == StatusCode::FORBIDDEN, "{status}");
    }
    let (status, _) = e
        .call(
            Method::PATCH,
            &uri,
            w.member.auth(),
            Some(json!({ "body": "" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let other = say(&e, &w.admin, w.general, "admin words").await;
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/pods/messages/{}", id(&other)),
            w.member.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = e.call(Method::DELETE, &uri, w.admin.auth(), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "admins moderate");
    let (status, _) = e.call(Method::DELETE, &uri, w.admin.auth(), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "already deleted");
    let (status, _) = e
        .call(
            Method::PATCH,
            &uri,
            w.member.auth(),
            Some(json!({ "body": "revive" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let h = history(&e, &w.owner, w.general, "").await;
    let tomb = items(&h).iter().find(|x| id(x) == id(&m)).unwrap();
    assert_eq!(
        (tomb["deleted"].clone(), tomb["body"].clone()),
        (json!(true), json!(""))
    );
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/pods/messages/{}", Uuid::new_v4()),
            w.owner.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn reactions_are_from_the_set_and_idempotent() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let m = id(&say(&e, &w.owner, w.general, "react to me").await);

    let (status, res) = react(&e, &w.member, m, "👍", true).await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(
        res["reactions"],
        json!([{ "emoji": "👍", "count": 1, "me": true }])
    );
    let (_, res) = react(&e, &w.member, m, "👍", true).await;
    assert_eq!(res["reactions"][0]["count"], 1, "idempotent");
    let (_, res) = react(&e, &w.admin, m, "👍", true).await;
    assert_eq!(res["reactions"][0]["count"], 2);
    react(&e, &w.admin, m, "❤️", true).await;

    let h = history(&e, &w.owner, w.general, "").await;
    let r = &items(&h)[0]["reactions"];
    assert_eq!(r.as_array().unwrap().len(), 2);
    assert!(
        r.as_array().unwrap().iter().all(|x| x["me"] == false),
        "owner reacted to nothing"
    );

    for bad in ["💩", "x", "👍👍"] {
        let (status, _) = react(&e, &w.member, m, bad, true).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (status, _) = react(&e, &w.outsider, m, "👍", true).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, res) = react(&e, &w.member, m, "👍", false).await;
    assert_eq!(status, StatusCode::OK);
    let thumbs = res["reactions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["emoji"] == "👍")
        .unwrap()
        .clone();
    assert_eq!(
        (thumbs["count"].clone(), thumbs["me"].clone()),
        (json!(1), json!(false))
    );
    let (status, _) = react(&e, &w.member, m, "👍", false).await;
    assert_eq!(status, StatusCode::OK, "removing twice is fine");

    e.call(
        Method::DELETE,
        &format!("/api/v1/pods/messages/{m}"),
        w.owner.auth(),
        None,
    )
    .await;
    let (status, _) = react(&e, &w.member, m, "🔥", true).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "deleted messages take no reactions"
    );
    e.finish().await;
}

#[tokio::test]
async fn mentions_count_only_members_and_clear_on_read() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let m = say(
        &e,
        &w.owner,
        w.general,
        &format!(
            "hi @{} and @{} and @{} and @nobody_here",
            w.member.username.to_uppercase(),
            w.outsider.username,
            w.owner.username
        ),
    )
    .await;
    let mentioned: Vec<_> = m["mentions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["username"].clone())
        .collect();
    assert_eq!(
        mentioned,
        vec![json!(w.member.username)],
        "only other members"
    );

    let row = channel_row(&e, &w.member, w.pod, w.general).await;
    assert_eq!(
        (row["unread_count"].clone(), row["mention_count"].clone()),
        (json!(1), json!(1))
    );
    let mine = e.get_ok("/api/v1/pods/mine", w.member.auth()).await;
    assert_eq!(items(&mine)[0]["mention_count"], 1);
    let row = channel_row(&e, &w.admin, w.pod, w.general).await;
    assert_eq!(
        (row["unread_count"].clone(), row["mention_count"].clone()),
        (json!(1), json!(0))
    );

    let (status, _) = e
        .post(
            &format!("/api/v1/pods/channels/{}/read", w.general),
            w.member.auth(),
            json!({ "message_id": id(&m) }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let row = channel_row(&e, &w.member, w.pod, w.general).await;
    assert_eq!(
        (row["unread_count"].clone(), row["mention_count"].clone()),
        (json!(0), json!(0))
    );
    e.finish().await;
}

#[tokio::test]
async fn unread_counts_use_a_forward_only_read_cursor() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    say(&e, &w.owner, w.general, "before you joined").await;
    let late = e.signup(&E2e::username("late")).await;
    join_invite(&e, &late, &w.invite).await;
    let row = channel_row(&e, &late, w.pod, w.general).await;
    assert_eq!(
        row["unread_count"], 0,
        "history before joining is not unread"
    );

    let first = say(&e, &w.owner, w.general, "one").await;
    let second = say(&e, &w.admin, w.general, "two").await;
    say(&e, &late, w.general, "my own").await;
    let gone = say(&e, &w.member, w.general, "oops").await;
    e.call(
        Method::DELETE,
        &format!("/api/v1/pods/messages/{}", id(&gone)),
        w.member.auth(),
        None,
    )
    .await;
    let row = channel_row(&e, &late, w.pod, w.general).await;
    assert_eq!(
        row["unread_count"], 2,
        "own and deleted messages do not count"
    );
    let mine = e.get_ok("/api/v1/pods/mine", late.auth()).await;
    assert_eq!(items(&mine)[0]["unread_count"], 2);

    let read = |m: &Value| {
        let mid = id(m);
        let e = &e;
        let late = &late;
        async move {
            e.post(
                &format!("/api/v1/pods/channels/{}/read", w.general),
                late.auth(),
                json!({ "message_id": mid }),
            )
            .await
        }
    };
    assert_eq!(read(&first).await.0, StatusCode::NO_CONTENT);
    assert_eq!(
        channel_row(&e, &late, w.pod, w.general).await["unread_count"],
        1
    );
    assert_eq!(read(&second).await.0, StatusCode::NO_CONTENT);
    assert_eq!(
        read(&first).await.0,
        StatusCode::NO_CONTENT,
        "moving back is a no-op"
    );
    assert_eq!(
        channel_row(&e, &late, w.pod, w.general).await["unread_count"],
        0
    );

    let ann = say(&e, &w.owner, w.announcements, "elsewhere").await;
    let (status, _) = e
        .post(
            &format!("/api/v1/pods/channels/{}/read", w.general),
            late.auth(),
            json!({ "message_id": id(&ann) }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "message from another channel"
    );
    let (status, _) = e
        .post(
            &format!("/api/v1/pods/channels/{}/read", w.general),
            w.outsider.auth(),
            json!({ "message_id": id(&first) }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Counts are capped at 100.
    sqlx::query(
        "INSERT INTO pod_messages (channel_id, author_id, body)
         SELECT $1, $2, 'bulk' FROM generate_series(1, 105)",
    )
    .bind(w.general)
    .bind(w.owner.id)
    .execute(&e.pool)
    .await
    .unwrap();
    assert_eq!(
        channel_row(&e, &late, w.pod, w.general).await["unread_count"],
        100
    );
    e.finish().await;
}

#[tokio::test]
async fn changes_since_catch_up_after_a_reconnect() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let old = say(&e, &w.owner, w.general, "old").await;
    let since = old["created_at"].as_str().unwrap().to_string();
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let new = say(&e, &w.admin, w.general, "new").await;
    e.call(
        Method::PATCH,
        &format!("/api/v1/pods/messages/{}", id(&old)),
        w.owner.auth(),
        Some(json!({ "body": "old, edited" })),
    )
    .await;
    e.call(
        Method::DELETE,
        &format!("/api/v1/pods/messages/{}", id(&new)),
        w.admin.auth(),
        None,
    )
    .await;

    let enc = common::pods::urlencode(&since);
    let ch = e
        .get_ok(
            &format!("/api/v1/pods/channels/{}/changes?since={enc}", w.general),
            w.member.auth(),
        )
        .await;
    let got: Vec<(Uuid, bool)> = items(&ch)
        .iter()
        .map(|m| (id(m), m["deleted"].as_bool().unwrap()))
        .collect();
    assert_eq!(
        got,
        vec![(id(&old), false), (id(&new), true)],
        "oldest change first"
    );
    assert_eq!(items(&ch)[0]["body"], "old, edited");

    let ch = e
        .get_ok(
            &format!(
                "/api/v1/pods/channels/{}/changes?since={enc}&limit=1",
                w.general
            ),
            w.member.auth(),
        )
        .await;
    assert_eq!(items(&ch).len(), 1);
    let cur = ch["next_cursor"].as_str().unwrap();
    let ch2 = e
        .get_ok(
            &format!(
                "/api/v1/pods/channels/{}/changes?since={enc}&limit=1&cursor={cur}",
                w.general
            ),
            w.member.auth(),
        )
        .await;
    assert_eq!(
        items(&ch2).iter().map(id).collect::<Vec<_>>(),
        vec![id(&new)]
    );

    for bad in ["yesterday", ""] {
        let (status, _) = e
            .get(
                &format!("/api/v1/pods/channels/{}/changes?since={bad}", w.general),
                w.member.auth(),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    let (status, _) = e
        .get(
            &format!("/api/v1/pods/channels/{}/changes?since={enc}", w.general),
            w.outsider.auth(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    e.finish().await;
}

// ------------------------------------------------------------ moderation --

#[tokio::test]
async fn kicks_follow_the_role_hierarchy() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let kick = |actor: &common::harness::Session, target: Uuid| {
        let uri = format!("/api/v1/pods/{}/members/{target}/kick", w.pod);
        let token = actor.token.clone();
        let e = &e;
        async move { e.post(&uri, Some(&token), json!({})).await.0 }
    };
    assert_eq!(kick(&w.member, w.admin.id).await, StatusCode::FORBIDDEN);
    assert_eq!(kick(&w.admin, w.owner.id).await, StatusCode::FORBIDDEN);
    assert_eq!(kick(&w.owner, w.owner.id).await, StatusCode::FORBIDDEN);
    assert_eq!(
        kick(&w.admin, w.outsider.id).await,
        StatusCode::NOT_FOUND,
        "not a member"
    );
    assert_eq!(kick(&w.admin, w.member.id).await, StatusCode::NO_CONTENT);
    let members = e
        .get_ok(&format!("/api/v1/pods/{}/members", w.pod), w.owner.auth())
        .await;
    assert_eq!(items(&members).len(), 2);
    // A kick is not a ban: they may come back.
    let (status, _) = join_invite(&e, &w.member, &w.invite).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        kick(&w.owner, w.admin.id).await,
        StatusCode::NO_CONTENT,
        "owner kicks admins"
    );
    e.finish().await;
}

#[tokio::test]
async fn bans_block_rejoining_until_lifted() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let bans = format!("/api/v1/pods/{}/bans", w.pod);
    let (status, _) = e
        .post(&bans, w.member.auth(), json!({ "user_id": w.admin.id }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = e
        .post(&bans, w.admin.auth(), json!({ "user_id": w.owner.id }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = e
        .post(
            &bans,
            w.admin.auth(),
            json!({ "user_id": w.member.id, "reason": "r".repeat(501) }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, ban) = e
        .post(
            &bans,
            w.admin.auth(),
            json!({ "user_id": w.member.id, "reason": "spam" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{ban}");
    // Banning a non-member pre-emptively is allowed.
    let (status, _) = e
        .post(&bans, w.admin.auth(), json!({ "user_id": w.outsider.id }))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = e
        .post(&bans, w.admin.auth(), json!({ "user_id": Uuid::new_v4() }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "unknown user");

    let list = e.get_ok(&bans, w.admin.auth()).await;
    assert_eq!(items(&list).len(), 2);
    let member_ban = items(&list)
        .iter()
        .find(|b| b["user"]["id"] == w.member.id.to_string())
        .unwrap();
    assert_eq!(member_ban["reason"], "spam");
    let (status, _) = e.get(&bans, w.member.auth()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    for (status, body) in [
        join_invite(&e, &w.member, &w.invite).await,
        e.post(
            &format!("/api/v1/pods/{}/join", w.pod),
            w.outsider.auth(),
            json!({}),
        )
        .await,
    ] {
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("banned"));
    }
    let (status, _) = send(&e, &w.member, w.general, json!({ "body": "still here?" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("{bans}/{}", w.member.id),
            w.admin.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("{bans}/{}", w.member.id),
            w.admin.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = join_invite(&e, &w.member, &w.invite).await;
    assert_eq!(status, StatusCode::OK);
    e.finish().await;
}

#[tokio::test]
async fn role_changes_are_owner_only() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let uri = |u: Uuid| format!("/api/v1/pods/{}/members/{u}", w.pod);
    let (status, _) = e
        .call(
            Method::PATCH,
            &uri(w.member.id),
            w.admin.auth(),
            Some(json!({ "role": "admin" })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = e
        .call(
            Method::PATCH,
            &uri(w.member.id),
            w.owner.auth(),
            Some(json!({ "role": "owner" })),
        )
        .await;
    assert!(
        status.is_client_error(),
        "ownership transfer is not supported"
    );
    let (status, _) = e
        .call(
            Method::PATCH,
            &uri(w.owner.id),
            w.owner.auth(),
            Some(json!({ "role": "member" })),
        )
        .await;
    assert!(status.is_client_error());
    let (status, m) = e
        .call(
            Method::PATCH,
            &uri(w.admin.id),
            w.owner.auth(),
            Some(json!({ "role": "member" })),
        )
        .await;
    assert_eq!(
        (status, m["role"].as_str()),
        (StatusCode::OK, Some("member"))
    );
    let (status, _) = e
        .post(
            &format!("/api/v1/pods/{}/invite/rotate", w.pod),
            w.admin.auth(),
            json!({}),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "demoted admin lost admin powers"
    );
    let (status, _) = e
        .call(
            Method::PATCH,
            &uri(w.outsider.id),
            w.owner.auth(),
            Some(json!({ "role": "admin" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn muted_members_cannot_post_or_react_until_unmuted() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let target = say(&e, &w.owner, w.general, "react here").await;
    let mute = format!("/api/v1/pods/{}/members/{}/mute", w.pod, w.member.id);
    for bad in [0, -1, 10_081] {
        let (status, _) = e
            .post(&mute, w.admin.auth(), json!({ "minutes": bad }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (status, _) = e
        .post(&mute, w.member.auth(), json!({ "minutes": 5 }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, m) = e.post(&mute, w.admin.auth(), json!({ "minutes": 5 })).await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert!(m["muted_until"].is_string());

    let (status, res) = send(&e, &w.member, w.general, json!({ "body": "can I talk?" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        res["error"]["message"].as_str().unwrap().contains("muted"),
        "{res}"
    );
    let (status, _) = react(&e, &w.member, id(&target), "👍", true).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Muted members can still read.
    history(&e, &w.member, w.general, "").await;

    let (status, _) = e
        .post(
            &format!("/api/v1/pods/{}/members/{}/mute", w.pod, w.owner.id),
            w.admin.auth(),
            json!({ "minutes": 5 }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "admins cannot mute the owner"
    );

    let (status, _) = e.call(Method::DELETE, &mute, w.admin.auth(), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    say(&e, &w.member, w.general, "thanks").await;
    e.finish().await;
}

#[tokio::test]
async fn sending_is_rate_limited_per_user_per_channel() {
    let e = E2e::bare_with(|c| {
        c.pods.msg_rate_count = 3;
        c.pods.msg_rate_window_secs = 60;
    })
    .await;
    let w = PodWorld::build(&e).await;
    for i in 0..3 {
        say(&e, &w.member, w.general, &format!("{i}")).await;
    }
    let (status, res) = send(&e, &w.member, w.general, json!({ "body": "too fast" })).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{res}");
    assert_eq!(err_code(&res), "rate_limited");
    say(&e, &w.admin, w.general, "others are unaffected").await;
    say(&e, &w.owner, w.announcements, "other channels too").await;
    e.finish().await;
}

#[tokio::test]
async fn members_list_shows_roles_and_mutes() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let list = e
        .get_ok(
            &format!("/api/v1/pods/{}/members?limit=2", w.pod),
            w.member.auth(),
        )
        .await;
    assert_eq!(items(&list).len(), 2);
    let cur = list["next_cursor"].as_str().unwrap();
    let rest = e
        .get_ok(
            &format!("/api/v1/pods/{}/members?limit=2&cursor={cur}", w.pod),
            w.member.auth(),
        )
        .await;
    let all: Vec<Value> = items(&list).iter().chain(items(&rest)).cloned().collect();
    assert_eq!(all.len(), 3);
    let role_of = |u: Uuid| {
        all.iter()
            .find(|m| m["user"]["id"] == u.to_string())
            .unwrap()["role"]
            .clone()
    };
    assert_eq!(role_of(w.owner.id), "owner");
    assert_eq!(role_of(w.admin.id), "admin");
    assert_eq!(role_of(w.member.id), "member");
    assert!(all.iter().all(|m| m["online"] == false), "nobody connected");
    let (status, _) = e
        .get(
            &format!("/api/v1/pods/{}/members", w.pod),
            w.outsider.auth(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    e.finish().await;
}

#[tokio::test]
async fn expired_tokens_are_rejected() {
    let e = E2e::bare().await;
    let ava = e.signup(&E2e::username("ava")).await;
    let now = chrono::Utc::now().timestamp();
    let claims = circleup_backend::core::auth::jwt::Claims {
        sub: ava.id,
        typ: circleup_backend::core::auth::jwt::TokenKind::Access,
        iss: e.config.jwt.issuer.clone(),
        iat: now - 7_200,
        exp: now - 3_600,
    };
    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(e.config.jwt.secret.as_bytes()),
    )
    .unwrap();
    let (status, _) = e.get("/api/v1/pods/mine", Some(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    e.finish().await;
}

// ------------------------------------------------------- mock data (unit) --

#[test]
fn pods_catalogue_passes_the_api_rules() {
    use circleup_backend::features::pods::validate;
    use common::catalog::{Role, PERSONAS};
    use common::pods_catalog::{render_message, MESSAGES, PODS, REACTIONS};

    let mut names = std::collections::HashSet::new();
    for pod in PODS {
        assert_eq!(validate::pod_name(pod.name).unwrap(), pod.name);
        assert_eq!(
            validate::pod_description(pod.description).unwrap(),
            pod.description
        );
        assert!(names.insert(pod.name), "unique names");
        assert!(matches!(pod.visibility, "public" | "private"));
        assert_eq!(PERSONAS[pod.owner].role, Role::Creator, "{}", pod.name);
        for a in pod.admins {
            assert!(*a < PERSONAS.len() && *a != pod.owner, "{}", pod.name);
        }
        assert_eq!(pod.channels[0].name, "general");
        assert_eq!(pod.channels[0].kind, "text");
        let mut chans = std::collections::HashSet::new();
        for ch in pod.channels {
            assert_eq!(validate::channel_name(ch.name).unwrap(), ch.name);
            assert!(matches!(ch.kind, "text" | "announcement"));
            assert!(chans.insert(ch.name));
        }
    }
    assert!(PODS.iter().any(|p| p.visibility == "private"));
    for i in 0..MESSAGES.len() {
        let m = render_message(i, "mock_ava");
        assert_eq!(validate::message_body(&m).unwrap(), m);
        assert!(!m.contains("{name}"));
    }
    assert!(
        MESSAGES.iter().any(|m| m.contains("@{name}")),
        "some lines mention someone"
    );
    assert!(REACTIONS.iter().all(|r| validate::is_allowed_emoji(r)));
}

#[tokio::test]
async fn pod_world_builds_a_consistent_community() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let pod = e
        .get_ok(&format!("/api/v1/pods/{}", w.pod), w.owner.auth())
        .await;
    assert_eq!(pod["member_count"], 3);
    let chans = common::pods::channels(&e, &w.owner, w.pod).await;
    assert_eq!(chans.len(), 2);
    let ann = chans.iter().find(|c| id(c) == w.announcements).unwrap();
    assert_eq!(ann["kind"], "announcement");
    assert_eq!(common::pods::general(&e, &w.owner, w.pod).await, w.general);
    let private = e
        .get_ok(&format!("/api/v1/pods/{}", w.private_pod), w.owner.auth())
        .await;
    assert_eq!(
        (
            private["visibility"].as_str(),
            private["member_count"].clone()
        ),
        (Some("private"), json!(1))
    );
    e.finish().await;
}
