//! Who may do what inside a pod. Pure functions: handlers load the facts
//! (roles, channel kind, mute) and ask here, so every rule has a unit test.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::core::error::AppError;

/// Ordered: `Member < Admin < Owner`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Member,
    Admin,
    Owner,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "member" => Some(Role::Member),
            "admin" => Some(Role::Admin),
            "owner" => Some(Role::Owner),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Member => "member",
            Role::Admin => "admin",
            Role::Owner => "owner",
        }
    }

    /// Admins and the owner manage the pod (settings, channels, moderation).
    pub fn is_admin(self) -> bool {
        self >= Role::Admin
    }
}

/// May `actor` kick/ban/mute `target`? The owner may act on anyone but
/// themself; an admin only on plain members; members on nobody.
pub fn can_moderate(actor: Role, target: Role, actor_is_target: bool) -> bool {
    if actor_is_target {
        return false;
    }
    match actor {
        Role::Owner => true,
        Role::Admin => target == Role::Member,
        Role::Member => false,
    }
}

/// May someone with `role` post in a channel of `kind` right now?
pub fn check_can_post(
    role: Role,
    channel_kind: &str,
    muted_until: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    if channel_kind == "announcement" && !role.is_admin() {
        return Err(AppError::Forbidden);
    }
    check_not_muted(muted_until, now)
}

/// Is the member muted at `now`? Muted members can neither post nor react.
pub fn check_not_muted(
    muted_until: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    match muted_until {
        Some(until) if until > now => Err(AppError::Denied(format!(
            "you are muted in this pod until {}",
            until.to_rfc3339()
        ))),
        _ => Ok(()),
    }
}

/// Delete: the author, or any admin/owner (moderation).
pub fn can_delete_message(actor: Uuid, actor_role: Role, author: Uuid) -> bool {
    actor == author || actor_role.is_admin()
}

/// Edit: the author only.
pub fn can_edit_message(actor: Uuid, author: Uuid) -> bool {
    actor == author
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn roles_parse_round_trip_and_order() {
        for r in [Role::Member, Role::Admin, Role::Owner] {
            assert_eq!(Role::parse(r.as_str()), Some(r));
        }
        assert_eq!(Role::parse("superuser"), None);
        assert_eq!(Role::parse("Owner"), None, "case-sensitive DB values");
        assert!(Role::Member < Role::Admin && Role::Admin < Role::Owner);
        assert!(!Role::Member.is_admin() && Role::Admin.is_admin() && Role::Owner.is_admin());
    }

    #[test]
    fn moderation_follows_the_hierarchy() {
        use Role::*;
        assert!(can_moderate(Owner, Admin, false));
        assert!(can_moderate(Owner, Member, false));
        assert!(
            !can_moderate(Owner, Owner, true),
            "owner cannot act on themself"
        );
        assert!(can_moderate(Admin, Member, false));
        assert!(
            !can_moderate(Admin, Admin, false),
            "admins cannot act on each other"
        );
        assert!(!can_moderate(Admin, Admin, true));
        assert!(!can_moderate(Admin, Owner, false));
        assert!(!can_moderate(Member, Member, false));
        assert!(!can_moderate(Member, Member, true));
    }

    #[test]
    fn posting_rules_cover_announcements_and_mutes() {
        let now = Utc::now();
        assert!(check_can_post(Role::Member, "text", None, now).is_ok());
        assert!(matches!(
            check_can_post(Role::Member, "announcement", None, now),
            Err(AppError::Forbidden)
        ));
        assert!(check_can_post(Role::Admin, "announcement", None, now).is_ok());
        assert!(check_can_post(Role::Owner, "announcement", None, now).is_ok());

        let later = now + Duration::minutes(5);
        let err = check_can_post(Role::Member, "text", Some(later), now).unwrap_err();
        assert!(
            matches!(err, AppError::Denied(ref m) if m.contains("muted")),
            "{err}"
        );
        // An expired mute no longer applies.
        assert!(
            check_can_post(Role::Member, "text", Some(now - Duration::seconds(1)), now).is_ok()
        );
        assert!(check_not_muted(Some(later), now).is_err());
        assert!(check_not_muted(None, now).is_ok());
    }

    #[test]
    fn message_ownership_rules() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!(can_edit_message(a, a));
        assert!(
            !can_edit_message(b, a),
            "admins cannot rewrite others' words"
        );
        assert!(can_delete_message(a, Role::Member, a));
        assert!(!can_delete_message(b, Role::Member, a));
        assert!(can_delete_message(b, Role::Admin, a));
        assert!(can_delete_message(b, Role::Owner, a));
    }
}
