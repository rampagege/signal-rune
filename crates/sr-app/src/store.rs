//! Thin wrapper around `SqliteStore` that can keep the original content of messages deleted for
//! everyone instead of letting presage blank them to an empty `NullMessage`.
//!
//! When presage processes a remote delete (`DataMessage.delete`), it replaces the target row in
//! SQLite with a `NullMessage` whose sender is the nil UUID. With "keep deleted messages" on
//! (`prefs::keep_deleted`, off by default), `Store::save_message` intercepts that blanking
//! write: if the original row is already stored, it leaves the row untouched in SQLCipher and
//! records `(thread, timestamp)` in `prefs::RemoteDeleted` so the UI shows the message as
//! deleted while keeping what it originally said. Off, the row is blanked as in Signal.
//!
//! Local-only deletes (`delete_message`), disappearing-message expiry, and deleting a whole
//! thread still genuinely delete rows from SQLite and clear their entries from `RemoteDeleted`.

use std::future::Future;
use std::ops::RangeBounds;

use chrono::{DateTime, Utc};
use presage::AvatarBytes;
use presage::libsignal_service::content::{Content, ContentBody};
use presage::libsignal_service::libsignal_account_keys::AccountEntropyPool;
use presage::libsignal_service::prelude::{MasterKey, ProfileKey, Uuid};
use presage::libsignal_service::protocol::{Aci, IdentityKeyPair, SenderCertificate, ServiceId};
use presage::libsignal_service::zkgroup::GroupMasterKeyBytes;
use presage::libsignal_service::Profile;
use presage::manager::RegistrationData;
use presage::model::contacts::Contact;
use presage::model::groups::Group;
use presage::model::identity::OnNewIdentity;
use presage::model::settings::Settings;
use presage::model::stories::Story;
use presage::store::{ContentExt as _, ContentsStore, MessagesQueryParams, StateStore, StickerPack, Store as PresageStore, StoriesStore, Thread};
use presage_store_sqlite::{SqliteStore, SqliteStoreError};

/// Whether `content` is the empty `NullMessage` presage writes to blank a remotely-deleted row.
pub fn is_remote_delete_blank(content: &Content) -> bool {
    matches!(content.body, ContentBody::NullMessage(_)) && content.metadata.sender.raw_uuid().is_nil()
}

#[derive(Clone)]
pub struct AppStore {
    inner: SqliteStore,
    /// Test hook: when set, records intercepted deletes here instead of `prefs::RemoteDeleted`.
    #[cfg(test)]
    recorded: Option<std::sync::Arc<std::sync::Mutex<Vec<(String, u64)>>>>,
    /// Test hook: keep deleted messages or not, over `prefs::keep_deleted`.
    #[cfg(test)]
    keep: Option<bool>,
}

impl AppStore {
    pub async fn open_with_passphrase(path: &str, passphrase: Option<&str>, on_new_identity: OnNewIdentity) -> Result<Self, SqliteStoreError> {
        let inner = SqliteStore::open_with_passphrase(path, passphrase, on_new_identity).await?;
        Ok(Self {
            inner,
            #[cfg(test)]
            recorded: None,
            #[cfg(test)]
            keep: None,
        })
    }

    fn keeps_deleted(&self) -> bool {
        #[cfg(test)]
        if let Some(keep) = self.keep {
            return keep;
        }
        crate::prefs::keep_deleted()
    }

    fn note_remote_deleted(&self, thread: &Thread, ts: u64) {
        let key = crate::model::thread_key(thread);
        #[cfg(test)]
        if let Some(rec) = &self.recorded {
            rec.lock().unwrap().push((key, ts));
            return;
        }
        crate::prefs::RemoteDeleted::add(&key, ts);
    }
}

impl StateStore for AppStore {
    type StateStoreError = SqliteStoreError;

    fn load_registration_data(&self) -> impl Future<Output = Result<Option<RegistrationData>, Self::StateStoreError>> {
        self.inner.load_registration_data()
    }

    fn set_aci_identity_key_pair(&self, key_pair: IdentityKeyPair) -> impl Future<Output = Result<(), Self::StateStoreError>> {
        self.inner.set_aci_identity_key_pair(key_pair)
    }

    fn set_pni_identity_key_pair(&self, key_pair: IdentityKeyPair) -> impl Future<Output = Result<(), Self::StateStoreError>> {
        self.inner.set_pni_identity_key_pair(key_pair)
    }

    fn save_registration_data(&mut self, state: &RegistrationData) -> impl Future<Output = Result<(), Self::StateStoreError>> + Send {
        self.inner.save_registration_data(state)
    }

    fn sender_certificate(&self) -> impl Future<Output = Result<Option<SenderCertificate>, Self::StateStoreError>> {
        self.inner.sender_certificate()
    }

    fn save_sender_certificate(&self, certificate: &SenderCertificate) -> impl Future<Output = Result<(), Self::StateStoreError>> {
        self.inner.save_sender_certificate(certificate)
    }

    fn load_settings(&self) -> impl Future<Output = Result<Option<Settings>, Self::StateStoreError>> {
        self.inner.load_settings()
    }

    fn save_settings(&mut self, settings: &Settings) -> impl Future<Output = Result<(), Self::StateStoreError>> + Send {
        self.inner.save_settings(settings)
    }

    fn is_registered(&self) -> impl Future<Output = bool> {
        self.inner.is_registered()
    }

    fn clear_registration(&mut self) -> impl Future<Output = Result<(), Self::StateStoreError>> {
        self.inner.clear_registration()
    }

    fn fetch_master_key(&self) -> impl Future<Output = Result<Option<MasterKey>, Self::StateStoreError>> {
        self.inner.fetch_master_key()
    }

    fn store_master_key(&self, master_key: Option<&MasterKey>) -> impl Future<Output = Result<(), Self::StateStoreError>> {
        self.inner.store_master_key(master_key)
    }

    fn fetch_account_entropy_pool(&self) -> impl Future<Output = Result<Option<AccountEntropyPool>, Self::StateStoreError>> {
        self.inner.fetch_account_entropy_pool()
    }

    fn store_account_entropy_pool(&self, aep: Option<&AccountEntropyPool>) -> impl Future<Output = Result<(), Self::StateStoreError>> {
        self.inner.store_account_entropy_pool(aep)
    }
}

impl ContentsStore for AppStore {
    type ContentsStoreError = SqliteStoreError;
    type ContactsIter = <SqliteStore as ContentsStore>::ContactsIter;
    type GroupsIter = <SqliteStore as ContentsStore>::GroupsIter;
    type MessagesIter = <SqliteStore as ContentsStore>::MessagesIter;
    type StickerPacksIter = <SqliteStore as ContentsStore>::StickerPacksIter;

    fn clear_profiles(&mut self) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.clear_profiles()
    }

    fn clear_contents(&mut self) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        async move {
            crate::prefs::RemoteDeleted::clear_all();
            self.inner.clear_contents().await
        }
    }

    fn clear_messages(&mut self) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        async move {
            crate::prefs::RemoteDeleted::clear_all();
            self.inner.clear_messages().await
        }
    }

    fn clear_thread(&mut self, thread: &Thread) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        let key = crate::model::thread_key(thread);
        async move {
            crate::prefs::RemoteDeleted::clear_thread(&key);
            self.inner.clear_thread(thread).await
        }
    }

    fn save_message(&self, thread: &Thread, message: Content) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        async move {
            if is_remote_delete_blank(&message) && self.keeps_deleted() {
                let ts = message.timestamp();
                if let Ok(Some(existing)) = self.inner.message(thread, ts).await
                    && !is_remote_delete_blank(&existing)
                {
                    self.note_remote_deleted(thread, ts);
                    return Ok(());
                }
            }
            self.inner.save_message(thread, message).await
        }
    }

    fn delete_message(&mut self, thread: &Thread, timestamp: u64) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> {
        let key = crate::model::thread_key(thread);
        async move {
            crate::prefs::RemoteDeleted::remove(&key, &[timestamp]);
            self.inner.delete_message(thread, timestamp).await
        }
    }

    fn message(&self, thread: &Thread, timestamp: u64) -> impl Future<Output = Result<Option<Content>, Self::ContentsStoreError>> {
        self.inner.message(thread, timestamp)
    }

    fn thread_for_sender_and_timestamp(&self, sender: &ServiceId, timestamp: u64) -> impl Future<Output = Result<Option<Thread>, Self::ContentsStoreError>> {
        self.inner.thread_for_sender_and_timestamp(sender, timestamp)
    }

    fn messages<R: RangeBounds<u64>, P: Into<MessagesQueryParams<R>>>(&self, thread: &Thread, params: P) -> impl Future<Output = Result<Self::MessagesIter, Self::ContentsStoreError>> {
        self.inner.messages(thread, params)
    }

    fn clear_contacts(&mut self) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.clear_contacts()
    }

    fn save_contact(&mut self, contacts: &Contact) -> impl Future<Output = Result<(), Self::ContentsStoreError>> + Send {
        self.inner.save_contact(contacts)
    }

    fn contacts(&self) -> impl Future<Output = Result<Self::ContactsIter, Self::ContentsStoreError>> {
        self.inner.contacts()
    }

    fn contact_by_id(&self, id: &ServiceId) -> impl Future<Output = Result<Option<Contact>, Self::ContentsStoreError>> + Send {
        self.inner.contact_by_id(id)
    }

    fn clear_groups(&mut self) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.clear_groups()
    }

    fn save_group(&self, master_key: GroupMasterKeyBytes, group: impl Into<Group>) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.save_group(master_key, group)
    }

    fn groups(&self) -> impl Future<Output = Result<Self::GroupsIter, Self::ContentsStoreError>> {
        self.inner.groups()
    }

    fn group(&self, master_key: GroupMasterKeyBytes) -> impl Future<Output = Result<Option<Group>, Self::ContentsStoreError>> {
        self.inner.group(master_key)
    }

    fn mark_group_left(&self, master_key: GroupMasterKeyBytes) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.mark_group_left(master_key)
    }

    fn is_group_left(&self, master_key: GroupMasterKeyBytes) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> {
        self.inner.is_group_left(master_key)
    }

    fn set_blocked(&mut self, thread: &Thread, blocked: bool) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.set_blocked(thread, blocked)
    }

    fn is_blocked(&self, thread: &Thread) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> {
        self.inner.is_blocked(thread)
    }

    fn blocked(&self) -> impl Future<Output = Result<Vec<Thread>, Self::ContentsStoreError>> {
        self.inner.blocked()
    }

    fn save_group_avatar(&self, master_key: GroupMasterKeyBytes, path: &str, avatar: &AvatarBytes) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.save_group_avatar(master_key, path, avatar)
    }

    fn group_avatar(&self, master_key: GroupMasterKeyBytes, path: &str) -> impl Future<Output = Result<Option<AvatarBytes>, Self::ContentsStoreError>> {
        self.inner.group_avatar(master_key, path)
    }

    fn upsert_profile_key(&mut self, uuid: &Uuid, key: ProfileKey) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> + Send {
        self.inner.upsert_profile_key(uuid, key)
    }

    fn profile_key(&self, service_id: &ServiceId) -> impl Future<Output = Result<Option<ProfileKey>, Self::ContentsStoreError>> + Send {
        self.inner.profile_key(service_id)
    }

    fn save_profile(&mut self, uuid: Uuid, key: ProfileKey, profile: Profile, fetched_at: DateTime<Utc>) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.save_profile(uuid, key, profile, fetched_at)
    }

    fn profile(&self, uuid: Uuid, key: ProfileKey) -> impl Future<Output = Result<Option<Profile>, Self::ContentsStoreError>> {
        self.inner.profile(uuid, key)
    }

    fn profile_fetched_at(&self, uuid: Uuid, key: ProfileKey) -> impl Future<Output = Result<Option<DateTime<Utc>>, Self::ContentsStoreError>> {
        self.inner.profile_fetched_at(uuid, key)
    }

    fn save_profile_avatar(&mut self, uuid: Uuid, key: ProfileKey, path: &str, avatar: &AvatarBytes) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.save_profile_avatar(uuid, key, path, avatar)
    }

    fn profile_avatar(&self, uuid: Uuid, key: ProfileKey, path: &str) -> impl Future<Output = Result<Option<AvatarBytes>, Self::ContentsStoreError>> {
        self.inner.profile_avatar(uuid, key, path)
    }

    fn add_sticker_pack(&mut self, pack: &StickerPack) -> impl Future<Output = Result<(), Self::ContentsStoreError>> + Send {
        self.inner.add_sticker_pack(pack)
    }

    fn sticker_pack(&self, id: &[u8]) -> impl Future<Output = Result<Option<StickerPack>, Self::ContentsStoreError>> {
        self.inner.sticker_pack(id)
    }

    fn remove_sticker_pack(&mut self, id: &[u8]) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> {
        self.inner.remove_sticker_pack(id)
    }

    fn sticker_packs(&self) -> impl Future<Output = Result<Self::StickerPacksIter, Self::ContentsStoreError>> {
        self.inner.sticker_packs()
    }
}

impl StoriesStore for AppStore {
    fn save_story(&mut self, story: &Story) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.save_story(story)
    }

    fn story(&self, sender: &Aci, timestamp: u64) -> impl Future<Output = Result<Option<Story>, Self::ContentsStoreError>> {
        self.inner.story(sender, timestamp)
    }

    fn stories(&self) -> impl Future<Output = Result<Vec<Story>, Self::ContentsStoreError>> {
        self.inner.stories()
    }

    fn mark_story_viewed(&mut self, sender: &Aci, timestamp: u64) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> {
        self.inner.mark_story_viewed(sender, timestamp)
    }

    fn delete_story(&mut self, sender: &Aci, timestamp: u64) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> {
        self.inner.delete_story(sender, timestamp)
    }

    fn delete_stories_before(&mut self, timestamp: u64) -> impl Future<Output = Result<u64, Self::ContentsStoreError>> {
        self.inner.delete_stories_before(timestamp)
    }

    fn clear_stories(&mut self) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.clear_stories()
    }

    fn set_stories_hidden(&mut self, thread: &Thread, hidden: bool) -> impl Future<Output = Result<(), Self::ContentsStoreError>> {
        self.inner.set_stories_hidden(thread, hidden)
    }

    fn are_stories_hidden(&self, thread: &Thread) -> impl Future<Output = Result<bool, Self::ContentsStoreError>> {
        self.inner.are_stories_hidden(thread)
    }
}

impl PresageStore for AppStore {
    type Error = SqliteStoreError;
    type AciStore = <SqliteStore as PresageStore>::AciStore;
    type PniStore = <SqliteStore as PresageStore>::PniStore;

    fn clear(&mut self) -> impl Future<Output = Result<(), <Self as StateStore>::StateStoreError>> + Send {
        self.inner.clear()
    }

    fn aci_protocol_store(&self) -> Self::AciStore {
        self.inner.aci_protocol_store()
    }

    fn pni_protocol_store(&self) -> Self::PniStore {
        self.inner.pni_protocol_store()
    }

    fn close(&self) -> impl Future<Output = Result<(), Self::Error>> {
        self.inner.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use presage::libsignal_service::content::{DataMessage, Metadata};
    use presage::libsignal_service::protocol::DeviceId;
    use presage::proto::NullMessage;

    fn sample_content(sender: Uuid, ts: u64, body: ContentBody) -> Content {
        let at = DateTime::from_timestamp_millis(ts as i64).unwrap_or_default();
        Content {
            metadata: Metadata {
                sender: ServiceId::Aci(sender.into()),
                destination: ServiceId::Aci(sender.into()),
                sender_device: DeviceId::try_from(1u32).unwrap(),
                pni_verified: None,
                client_timestamp: at,
                server_timestamp: at,
                needs_receipt: false,
                unidentified_sender: false,
                was_plaintext: false,
                server_guid: None,
            },
            body,
        }
    }

    /// Blanking an existing message (what presage does on remote delete) keeps the original
    /// row intact in SQLite and records `(thread, ts)` instead; deleting a message we never
    /// had still stores the blank placeholder; explicit `delete_message` genuinely removes it.
    #[tokio::test]
    async fn remote_delete_blank_preserves_original_message() {
        let dir = std::env::temp_dir().join(format!("sr-store-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("test.db3");
        let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut store = AppStore::open_with_passphrase(&db.to_string_lossy(), None, OnNewIdentity::Trust).await.unwrap();
        store.recorded = Some(recorded.clone());
        store.keep = Some(true);

        let alice = Uuid::from_bytes([0x22; 16]);
        let thread = Thread::Contact(ServiceId::Aci(alice.into()));

        // 1. Save a real message.
        let dm = DataMessage { body: Some("secret before delete".into()), timestamp: Some(1000), ..Default::default() };
        store.save_message(&thread, sample_content(alice, 1000, ContentBody::DataMessage(dm))).await.unwrap();

        // 2. Presage tries to blank it with a nil-sender NullMessage on remote delete.
        let blank = sample_content(Uuid::nil(), 1000, ContentBody::NullMessage(NullMessage::default()));
        store.save_message(&thread, blank).await.unwrap();

        // Original row is still intact in SQLite, and the delete was recorded.
        let kept = store.message(&thread, 1000).await.unwrap().expect("original row preserved");
        match kept.body {
            ContentBody::DataMessage(d) => assert_eq!(d.body.as_deref(), Some("secret before delete")),
            other => panic!("expected original DataMessage, got {other:?}"),
        }
        assert_eq!(*recorded.lock().unwrap(), vec![(crate::model::thread_key(&thread), 1000)]);

        // 3. A blank for a timestamp we never had still saves as a placeholder.
        let unseen_blank = sample_content(Uuid::nil(), 2000, ContentBody::NullMessage(NullMessage::default()));
        store.save_message(&thread, unseen_blank).await.unwrap();
        let placeholder = store.message(&thread, 2000).await.unwrap().expect("placeholder stored");
        assert!(is_remote_delete_blank(&placeholder));

        // 4. Local-only delete genuinely deletes the row.
        assert!(store.delete_message(&thread, 1000).await.unwrap());
        assert!(store.message(&thread, 1000).await.unwrap().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Not keeping deleted messages (the default): presage's blank replaces the row, so what
    /// it said is gone from the store, and nothing is recorded.
    #[tokio::test]
    async fn remote_delete_blanks_the_row_unless_kept() {
        let dir = std::env::temp_dir().join(format!("sr-store-test-blank-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("test.db3");
        let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut store = AppStore::open_with_passphrase(&db.to_string_lossy(), None, OnNewIdentity::Trust).await.unwrap();
        store.recorded = Some(recorded.clone());
        store.keep = Some(false);

        let alice = Uuid::from_bytes([0x22; 16]);
        let thread = Thread::Contact(ServiceId::Aci(alice.into()));
        let dm = DataMessage { body: Some("secret before delete".into()), timestamp: Some(1000), ..Default::default() };
        store.save_message(&thread, sample_content(alice, 1000, ContentBody::DataMessage(dm))).await.unwrap();
        let blank = sample_content(Uuid::nil(), 1000, ContentBody::NullMessage(NullMessage::default()));
        store.save_message(&thread, blank).await.unwrap();

        let row = store.message(&thread, 1000).await.unwrap().expect("the blank is stored");
        assert!(is_remote_delete_blank(&row), "the words are gone");
        assert!(recorded.lock().unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
