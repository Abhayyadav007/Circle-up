//! Realtime fan-out: topics, an in-process broadcast hub, and presence.
//!
//! Features publish already-serialized JSON payloads to string topics (see
//! [`topic`]); WebSocket connections subscribe to the topics they are allowed
//! to see. [`RealtimeHub`] is a trait so a Redis (or NATS) backed hub can
//! replace [`InProcessHub`] when the API runs on more than one instance.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;
use uuid::Uuid;

/// A serialized event, shared by every subscriber without copying.
pub type Payload = Arc<str>;

/// Topic names. Keep them here so publishers and subscribers agree.
pub mod topic {
    use uuid::Uuid;

    /// Events of one pod channel (messages, reactions, typing).
    pub fn pod_channel(id: Uuid) -> String {
        format!("pod_channel:{id}")
    }

    /// Pod-wide events (presence, channel changes).
    pub fn pod(id: Uuid) -> String {
        format!("pod:{id}")
    }

    /// Private events for one user's connections (e.g. "you were kicked").
    pub fn user(id: Uuid) -> String {
        format!("user:{id}")
    }
}

/// Publish/subscribe plus presence. Implementations must be cheap to call
/// from request handlers (no awaiting).
pub trait RealtimeHub: Send + Sync + 'static {
    /// Send `payload` to every current subscriber of `topic`; returns how many
    /// subscribers it reached (0 when nobody listens: not an error).
    fn publish(&self, topic: &str, payload: Payload) -> usize;

    /// Start receiving `topic`. Dropping the receiver unsubscribes.
    fn subscribe(&self, topic: &str) -> broadcast::Receiver<Payload>;

    /// Record one more live connection for `user`; true if they just came online.
    fn connect(&self, user: Uuid) -> bool;

    /// Record one connection of `user` closing; true if they just went offline.
    fn disconnect(&self, user: Uuid) -> bool;

    /// Which of `users` have at least one live connection.
    fn online(&self, users: &[Uuid]) -> HashSet<Uuid>;
}

/// Single-process hub over `tokio::sync::broadcast` channels.
pub struct InProcessHub {
    capacity: usize,
    topics: Mutex<HashMap<String, broadcast::Sender<Payload>>>,
    connections: Mutex<HashMap<Uuid, usize>>,
}

impl InProcessHub {
    /// `capacity` is how many events a slow subscriber may lag behind before
    /// it is told it missed some (`RecvError::Lagged`).
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            topics: Mutex::new(HashMap::new()),
            connections: Mutex::new(HashMap::new()),
        }
    }

    /// Topics that currently have a channel allocated (for tests/metrics).
    pub fn topic_count(&self) -> usize {
        lock(&self.topics).len()
    }
}

impl Default for InProcessHub {
    fn default() -> Self {
        Self::new(256)
    }
}

impl RealtimeHub for InProcessHub {
    fn publish(&self, topic: &str, payload: Payload) -> usize {
        let mut topics = lock(&self.topics);
        let Some(tx) = topics.get(topic) else {
            return 0;
        };
        match tx.send(payload) {
            Ok(n) => n,
            Err(_) => {
                // Every receiver is gone: free the channel.
                topics.remove(topic);
                0
            }
        }
    }

    fn subscribe(&self, topic: &str) -> broadcast::Receiver<Payload> {
        let mut topics = lock(&self.topics);
        // Opportunistic sweep of topics nobody listens to any more.
        if topics.len() > 1_024 {
            topics.retain(|_, tx| tx.receiver_count() > 0);
        }
        topics
            .entry(topic.to_string())
            .or_insert_with(|| broadcast::channel(self.capacity).0)
            .subscribe()
    }

    fn connect(&self, user: Uuid) -> bool {
        let mut conns = lock(&self.connections);
        let n = conns.entry(user).or_insert(0);
        *n += 1;
        *n == 1
    }

    fn disconnect(&self, user: Uuid) -> bool {
        let mut conns = lock(&self.connections);
        match conns.get_mut(&user) {
            Some(n) if *n > 1 => {
                *n -= 1;
                false
            }
            Some(_) => {
                conns.remove(&user);
                true
            }
            None => false,
        }
    }

    fn online(&self, users: &[Uuid]) -> HashSet<Uuid> {
        let conns = lock(&self.connections);
        users
            .iter()
            .filter(|u| conns.contains_key(u))
            .copied()
            .collect()
    }
}

/// Lock a mutex, recovering from poisoning (a panicked holder cannot leave
/// these maps in a state worse than "slightly stale").
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::broadcast::error::{RecvError, TryRecvError};

    fn p(s: &str) -> Payload {
        Arc::from(s)
    }

    #[test]
    fn topic_names_are_namespaced() {
        let id = Uuid::from_u128(7);
        assert_eq!(topic::pod_channel(id), format!("pod_channel:{id}"));
        assert_eq!(topic::pod(id), format!("pod:{id}"));
        assert_eq!(topic::user(id), format!("user:{id}"));
    }

    #[tokio::test]
    async fn subscribers_receive_only_their_topic() {
        let hub = InProcessHub::new(8);
        let mut a = hub.subscribe("a");
        let mut a2 = hub.subscribe("a");
        let mut b = hub.subscribe("b");
        assert_eq!(hub.publish("a", p("one")), 2);
        assert_eq!(&*a.recv().await.unwrap(), "one");
        assert_eq!(&*a2.recv().await.unwrap(), "one");
        assert!(matches!(b.try_recv(), Err(TryRecvError::Empty)));
    }

    #[test]
    fn publishing_without_subscribers_is_a_no_op_and_frees_the_topic() {
        let hub = InProcessHub::new(8);
        assert_eq!(hub.publish("nobody", p("x")), 0);
        assert_eq!(hub.topic_count(), 0);
        let rx = hub.subscribe("t");
        assert_eq!(hub.topic_count(), 1);
        drop(rx);
        assert_eq!(hub.publish("t", p("x")), 0);
        assert_eq!(
            hub.topic_count(),
            0,
            "topic freed once its last subscriber left"
        );
    }

    #[tokio::test]
    async fn slow_subscribers_learn_they_lagged() {
        let hub = InProcessHub::new(2);
        let mut rx = hub.subscribe("t");
        for i in 0..5 {
            hub.publish("t", p(&i.to_string()));
        }
        assert!(matches!(rx.recv().await, Err(RecvError::Lagged(3))));
        assert_eq!(&*rx.recv().await.unwrap(), "3");
    }

    #[test]
    fn presence_counts_connections_per_user() {
        let hub = InProcessHub::new(8);
        let (u, v) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!(hub.connect(u), "first connection brings the user online");
        assert!(!hub.connect(u), "second device: already online");
        assert_eq!(hub.online(&[u, v]), HashSet::from([u]));
        assert!(!hub.disconnect(u), "one device still connected");
        assert!(hub.disconnect(u), "last connection closed");
        assert!(hub.online(&[u]).is_empty());
        assert!(
            !hub.disconnect(v),
            "disconnecting an unknown user is harmless"
        );
        assert!(hub.online(&[]).is_empty());
    }

    #[test]
    fn hub_is_usable_as_a_trait_object() {
        let hub: Arc<dyn RealtimeHub> = Arc::new(InProcessHub::default());
        assert_eq!(hub.publish("x", p("y")), 0);
    }
}
