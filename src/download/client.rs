use grammers_client::message::Message;
use grammers_client::peer::Peer;
use grammers_session::types::PeerRef;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use tokio::sync::RwLock;

use super::resolver::PeerSpec;

pub(crate) use tgx_core::client::ResilientClient;
pub(crate) use tgx_core::timeout::run_request;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) struct MessageCacheKey {
    pub(crate) peer_spec: PeerSpec,
    pub(crate) msg_id: i32,
}

#[derive(Default)]
pub(crate) struct DownloadCaches {
    pub(crate) username_peer_refs: RwLock<HashMap<String, PeerRef>>,
    pub(crate) id_peer_refs: RwLock<HashMap<i64, PeerRef>>,
    pub(crate) id_peers: RwLock<HashMap<i64, Peer>>,
    pub(crate) messages: RwLock<HashMap<MessageCacheKey, Message>>,
    pub(crate) dialog_cache_loaded: AtomicBool,
}
