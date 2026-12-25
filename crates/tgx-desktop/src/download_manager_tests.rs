use super::*;
use tgx_core::model::MediaId;

fn media(name: Option<&str>, mime: Option<&str>, kind: MediaKind, size: Option<u64>) -> Media {
    Media {
        id: MediaId("m1".into()),
        kind,
        mime_type: mime.map(str::to_string),
        size,
        file_name: name.map(str::to_string),
        width: None,
        height: None,
        duration: None,
        downloadable: true,
        waveform: None,
    }
}

#[test]
fn filenames_are_sanitized_extended_and_fallback_per_kind() {
    let doc = media(
        Some("../../report"),
        Some("application/pdf"),
        MediaKind::Document,
        Some(10),
    );
    assert_eq!(
        download_file_name(Some(&doc), PeerId(10), MessageId(7)),
        "report.pdf"
    );
    let photo = media(None, Some("image/jpeg"), MediaKind::Photo, Some(10));
    assert_eq!(
        download_file_name(Some(&photo), PeerId(10), MessageId(7)),
        "photo_10_7.jpg"
    );
    let audio = media(None, Some("audio/mpeg"), MediaKind::Audio, Some(10));
    assert_eq!(
        download_file_name(Some(&audio), PeerId(10), MessageId(8)),
        "audio_10_8.mp3"
    );
    let video = media(None, None, MediaKind::Video, None);
    assert_eq!(
        download_file_name(Some(&video), PeerId(1), MessageId(2)),
        "video_1_2.mp4"
    );
    assert_eq!(
        download_file_name(None, PeerId(1), MessageId(2)),
        "document_1_2"
    );
}

#[test]
fn enqueue_schedules_priorities_and_caps_active_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let mut manager = DownloadManager::new();
    let doc = media(
        Some("a.pdf"),
        Some("application/pdf"),
        MediaKind::Document,
        Some(100),
    );
    let EnqueueOutcome::Created(first) = manager
        .enqueue(PeerId(1), MessageId(1), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    let EnqueueOutcome::Created(second) = manager
        .enqueue(PeerId(1), MessageId(2), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    let EnqueueOutcome::Created(third) = manager
        .enqueue(PeerId(1), MessageId(3), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    assert_eq!(manager.next_queued(), Some(first));
    assert!(manager.note_started(first, RequestId(1)));
    assert_eq!(manager.next_queued(), Some(second));
    assert!(manager.note_started(second, RequestId(2)));
    assert_eq!(manager.next_queued(), None);
    assert!(manager.move_up(third));
    assert_eq!(
        manager
            .items()
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        vec![first, third, second]
    );
    assert_eq!(manager.items()[1].priority, 1);
    assert!(manager.move_down(third));
    assert_eq!(manager.next_queued(), None);
    assert_eq!(
        manager.on_progress(RequestId(1), 50, Some(100)),
        Some(first)
    );
    assert_eq!(manager.get(first).unwrap().progress(), Some(0.5));
}

#[test]
fn pause_resume_failure_finish_and_remove_transitions() {
    let dir = tempfile::tempdir().unwrap();
    let mut manager = DownloadManager::new();
    let doc = media(Some("a.bin"), None, MediaKind::Document, Some(100));
    let EnqueueOutcome::Created(id) = manager
        .enqueue(PeerId(1), MessageId(1), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    assert!(manager.note_started(id, RequestId(3)));
    assert_eq!(
        manager.request_pause(id),
        PauseOutcome::CancelRequest(id, RequestId(3))
    );
    assert_eq!(manager.get(id).unwrap().status, DownloadStatus::Stopping);
    assert_eq!(manager.on_stopped(RequestId(3)), Some(id));
    assert_eq!(manager.get(id).unwrap().status, DownloadStatus::Paused);

    assert!(manager.request_start(id));
    assert_eq!(manager.get(id).unwrap().status, DownloadStatus::Queued);
    assert!(manager.note_started(id, RequestId(4)));
    assert_eq!(manager.on_error(RequestId(4), "network".into()), Some(id));
    assert_eq!(manager.get(id).unwrap().status, DownloadStatus::Failed);

    assert!(manager.request_start(id));
    assert!(manager.note_started(id, RequestId(5)));
    let target = manager.get(id).unwrap().target_path.clone();
    fs::write(&target, vec![1u8; 100]).unwrap();
    assert_eq!(
        manager.on_finished(RequestId(5), Some(target.to_string_lossy().into_owned())),
        Some(id)
    );
    assert_eq!(manager.get(id).unwrap().status, DownloadStatus::Completed);

    let removed = manager.request_remove(id).unwrap();
    assert!(!removed.cleanup_partial);
    assert!(
        target.exists(),
        "completed file must survive history removal"
    );
    assert!(manager.is_empty());
}

#[test]
fn change_location_moves_partial_and_completed_files() {
    let dir = tempfile::tempdir().unwrap();
    let next = tempfile::tempdir().unwrap();
    let mut manager = DownloadManager::new();
    let doc = media(
        Some("clip.mp4"),
        Some("video/mp4"),
        MediaKind::Video,
        Some(50),
    );
    let EnqueueOutcome::Created(id) = manager
        .enqueue(PeerId(1), MessageId(1), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    let old_target = manager.get(id).unwrap().target_path.clone();
    let old_part = partial_download_path(&old_target);
    let old_state = partial_download_state_path(&old_part);
    fs::write(&old_part, vec![2u8; 50]).unwrap();
    fs::write(&old_state, b"{}").unwrap();
    assert_eq!(
        manager.change_location(id, next.path()).unwrap(),
        ChangeLocationOutcome::Changed(id)
    );
    let new_target = manager.get(id).unwrap().target_path.clone();
    assert_eq!(new_target.parent(), Some(next.path()));
    assert!(!old_part.exists() && !old_state.exists());
    assert!(partial_download_path(&new_target).exists());
    assert!(partial_download_state_path(&partial_download_path(&new_target)).exists());

    assert!(manager.note_started(id, RequestId(9)));
    fs::write(&new_target, vec![9u8; 50]).unwrap();
    assert_eq!(
        manager.on_finished(
            RequestId(9),
            Some(new_target.to_string_lossy().into_owned())
        ),
        Some(id)
    );
    let completed_old = new_target;
    let second_dir = tempfile::tempdir().unwrap();
    assert_eq!(
        manager.change_location(id, second_dir.path()).unwrap(),
        ChangeLocationOutcome::Changed(id)
    );
    let moved = manager.get(id).unwrap().target_path.clone();
    assert!(!completed_old.exists());
    assert_eq!(fs::read(&moved).unwrap(), vec![9u8; 50]);
}

#[test]
fn active_location_change_is_deferred_until_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let next = tempfile::tempdir().unwrap();
    let mut manager = DownloadManager::new();
    let doc = media(
        Some("clip.mp4"),
        Some("video/mp4"),
        MediaKind::Video,
        Some(50),
    );
    let EnqueueOutcome::Created(id) = manager
        .enqueue(PeerId(1), MessageId(1), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    assert!(manager.note_started(id, RequestId(11)));
    let old_target = manager.get(id).unwrap().target_path.clone();
    let old_part = partial_download_path(&old_target);
    fs::write(&old_part, vec![5u8; 50]).unwrap();
    assert_eq!(
        manager.change_location(id, next.path()).unwrap(),
        ChangeLocationOutcome::Deferred {
            id,
            cancel_request: Some(RequestId(11))
        }
    );
    assert_eq!(manager.get(id).unwrap().status, DownloadStatus::Stopping);
    assert_eq!(manager.on_stopped(RequestId(11)), Some(id));
    assert_eq!(manager.apply_pending_location(id).unwrap(), Some(id));
    let new_target = manager.get(id).unwrap().target_path.clone();
    assert_eq!(new_target.parent(), Some(next.path()));
    assert!(!old_part.exists());
    assert!(partial_download_path(&new_target).exists());
}

#[test]
fn persisted_records_roundtrip_and_interrupted_become_paused() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("saved.bin");
    let records = vec![
        DownloadRecord {
            id: Some(9),
            peer_id: 1,
            message_id: 2,
            file_name: "saved.bin".into(),
            target_path: target.to_string_lossy().into_owned(),
            total_bytes: 10,
            downloaded_bytes: 4,
            status: "downloading".into(),
            error: None,
            priority: 1,
        },
        DownloadRecord {
            id: Some(4),
            peer_id: 1,
            message_id: 1,
            file_name: "first.bin".into(),
            target_path: dir.path().join("first.bin").to_string_lossy().into_owned(),
            total_bytes: 20,
            downloaded_bytes: 20,
            status: "done".into(),
            error: None,
            priority: 0,
        },
    ];
    let mut manager = DownloadManager::new();
    manager.load_records(records);
    assert_eq!(manager.items().len(), 2);
    assert_eq!(manager.items()[0].message_id, MessageId(1));
    assert_eq!(manager.items()[0].status, DownloadStatus::Failed);
    assert_eq!(manager.items()[1].message_id, MessageId(2));
    assert_eq!(manager.items()[1].status, DownloadStatus::Paused);
    let record = manager.record_for(manager.items()[1].id).unwrap();
    assert_eq!(record.status, "paused");
    assert_eq!(record.id, Some(9));
    assert_eq!(record.downloaded_bytes, 4);
}

#[test]
fn unknown_total_bytes_persists_as_zero_and_roundtrips_as_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut manager = DownloadManager::new();
    let unknown = media(Some("stream.bin"), None, MediaKind::Document, None);
    let EnqueueOutcome::Created(id) = manager
        .enqueue(PeerId(2), MessageId(10), Some(&unknown), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    let record = manager.record_for(id).unwrap();
    assert_eq!(record.total_bytes, 0);

    let mut restored = DownloadManager::new();
    restored.load_records(vec![record]);
    assert_eq!(restored.items().len(), 1);
    assert_eq!(restored.items()[0].total_bytes, None);
}

#[test]
fn load_records_keeps_stopping_as_paused_and_deduplicates_messages() {
    let dir = tempfile::tempdir().unwrap();
    let path_a = dir.path().join("a.bin").to_string_lossy().into_owned();
    let path_b = dir.path().join("b.bin").to_string_lossy().into_owned();
    let mut manager = DownloadManager::new();
    manager.load_records(vec![
        DownloadRecord {
            id: Some(1),
            peer_id: 5,
            message_id: 20,
            file_name: "a.bin".into(),
            target_path: path_a,
            total_bytes: 50,
            downloaded_bytes: 10,
            status: "stopping".into(),
            error: None,
            priority: 0,
        },
        DownloadRecord {
            id: Some(2),
            peer_id: 5,
            message_id: 20,
            file_name: "b.bin".into(),
            target_path: path_b,
            total_bytes: 50,
            downloaded_bytes: 10,
            status: "paused".into(),
            error: None,
            priority: 1,
        },
    ]);
    assert_eq!(manager.items().len(), 1);
    assert_eq!(manager.items()[0].status, DownloadStatus::Paused);
    assert_eq!(manager.items()[0].file_name, "a.bin");
}

#[test]
fn deferred_location_moves_completed_file_if_download_finishes_before_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let next = tempfile::tempdir().unwrap();
    let mut manager = DownloadManager::new();
    let doc = media(
        Some("clip.mp4"),
        Some("video/mp4"),
        MediaKind::Video,
        Some(50),
    );
    let EnqueueOutcome::Created(id) = manager
        .enqueue(PeerId(1), MessageId(1), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    assert!(manager.note_started(id, RequestId(12)));
    let old_target = manager.get(id).unwrap().target_path.clone();
    assert_eq!(
        manager.change_location(id, next.path()).unwrap(),
        ChangeLocationOutcome::Deferred {
            id,
            cancel_request: Some(RequestId(12))
        }
    );
    fs::write(&old_target, vec![7u8; 50]).unwrap();
    assert_eq!(
        manager.on_finished(
            RequestId(12),
            Some(old_target.to_string_lossy().into_owned())
        ),
        Some(id)
    );
    let item = manager.get(id).unwrap();
    assert_eq!(item.status, DownloadStatus::Completed);
    assert_eq!(item.target_path.parent(), Some(next.path()));
    assert!(!old_target.exists());
    assert_eq!(fs::read(&item.target_path).unwrap(), vec![7u8; 50]);
}

#[test]
fn bulk_pause_resume_clear_completed_and_filters() {
    let dir = tempfile::tempdir().unwrap();
    let mut manager = DownloadManager::new();
    let doc = media(Some("file.bin"), None, MediaKind::Document, Some(100));
    let EnqueueOutcome::Created(a) = manager
        .enqueue(PeerId(1), MessageId(1), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    let EnqueueOutcome::Created(b) = manager
        .enqueue(PeerId(1), MessageId(2), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    let EnqueueOutcome::Created(c) = manager
        .enqueue(PeerId(1), MessageId(3), Some(&doc), dir.path())
        .unwrap()
    else {
        panic!("expected created");
    };
    assert!(manager.note_started(a, RequestId(1)));
    let a_path = manager.get(a).unwrap().target_path.clone();
    fs::write(&a_path, vec![1u8; 100]).unwrap();
    assert_eq!(
        manager.on_finished(RequestId(1), Some(a_path.to_string_lossy().into_owned())),
        Some(a)
    );
    assert!(manager.note_started(b, RequestId(2)));

    assert_eq!(manager.completed_count(), 1);
    assert_eq!(manager.active_count(), 1);
    assert_eq!(manager.queued_count(), 1);
    assert_eq!(manager.in_progress_count(), 2);
    assert!(DownloadFilter::Completed.matches(DownloadStatus::Completed));
    assert!(!DownloadFilter::Active.matches(DownloadStatus::Completed));
    assert!(DownloadFilter::Active.matches(DownloadStatus::Paused));
    assert!(DownloadFilter::Failed.matches(DownloadStatus::Failed));

    let paused = manager.pause_all();
    assert_eq!(paused.len(), 2);
    assert_eq!(manager.get(b).unwrap().status, DownloadStatus::Stopping);
    assert_eq!(manager.get(c).unwrap().status, DownloadStatus::Paused);
    assert_eq!(manager.on_stopped(RequestId(2)), Some(b));
    assert_eq!(manager.paused_count(), 2);

    let resumed = manager.resume_all();
    assert_eq!(resumed, vec![b, c]);
    assert_eq!(manager.queued_count(), 2);

    let cleared = manager.clear_completed();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0].item.id, a);
    assert!(a_path.exists());
    assert_eq!(manager.items().len(), 2);
    assert_eq!(manager.items()[0].priority, 0);
    assert_eq!(manager.items()[1].priority, 1);
}
