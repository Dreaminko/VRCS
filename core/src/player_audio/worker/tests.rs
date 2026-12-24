use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::engine::Engine;
use super::key_acquisition::acquisition_samples;
use super::*;
use crate::config::{PlayerSourceOverride, PlayerViewPriorityConfig};
use crate::models::SpeakerIdentity;
use crate::player_audio::connection::Connection;
use crate::player_audio::crypto::SessionKey;
use crate::player_audio::opus::Opus;
use crate::player_audio::protocol::{self, VoicePacket};

#[cfg(target_os = "linux")]
#[test]
fn helper_failure_waits_for_replacement_game_but_live_game_errors_fail() {
    let pid = std::process::id();
    let created = crate::player_audio::helper::procfs::starttime(pid).unwrap();
    let cache = SessionCache::default();
    let owner = ProcessIdentity { pid, created };
    for error in [
        "helper disconnected",
        "permission denied",
        "invalid helper protocol",
    ] {
        assert_eq!(
            finish_helper_session(owner, Err(error.into()), &cache),
            Err(error.into())
        );
    }
    let replaced = ProcessIdentity {
        created: created.wrapping_add(1),
        ..owner
    };
    assert!(finish_helper_session(replaced, Err("helper disconnected".into()), &cache).is_ok());
}

#[test]
fn visibility_tracks_remote_moves_departures_batch_heading_and_voice_detach() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    );
    engine.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let now = Instant::now();
    let mut nonce = 0;
    let mut receive = |engine: &mut Engine, messages: Vec<Vec<u8>>, incoming: bool| {
        nonce += 1;
        let mut bytes = vec![messages.len() as u8, 0, 0, 0, 0];
        for message in messages {
            bytes.extend([7, 0, 0, 0]);
            bytes.extend((message.len() as u32 + 12).to_be_bytes());
            bytes.extend([0; 4]);
            bytes.extend(message);
        }
        let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
        engine.receive_packet(
            connection.clone(),
            incoming,
            &packet,
            &bytes,
            now,
            true,
            false,
        );
    };
    let mut heading = event_12_at(None, 10, [0.0, 0.0, 0.0]);
    heading[9] += 1;
    heading.push(0); // 0x47 high bits encode an east-facing 90-degree yaw.
    // A later no-heading sample must not erase the earlier heading.
    receive(
        &mut engine,
        vec![heading, event_12_at(None, 11, [0.0, 0.0, 0.0])],
        false,
    );
    receive(
        &mut engine,
        vec![event_12_at(Some(7), 10, [5.0, 0.0, 0.0])],
        true,
    );
    assert_eq!(status.lock().unwrap().proximity.in_view_players, 1);
    receive(
        &mut engine,
        vec![event_12_at(Some(7), 11, [-5.0, 0.0, 0.0])],
        true,
    );
    assert_eq!(status.lock().unwrap().proximity.in_view_players, 0);
    receive(
        &mut engine,
        vec![event_12_at(Some(7), 12, [5.0, 0.0, 0.0])],
        true,
    );
    assert_eq!(status.lock().unwrap().proximity.in_view_players, 1);
    receive(&mut engine, vec![vec![0xf3, 4, 254, 1, 254, 11, 7]], true);
    assert_eq!(status.lock().unwrap().proximity.in_view_players, 0);
    outputs.lock().unwrap().voice_failed("detached".into());
    engine.reconcile_voice(std::path::Path::new("unused.dll"));
    receive(
        &mut engine,
        vec![event_12_at(None, 12, [0.0, 0.0, 0.0])],
        false,
    );
    engine.tick(now + Duration::from_millis(250));
    let status = status.lock().unwrap();
    assert!(!status.proximity.view_enabled);
    assert!(!status.proximity.local_view);
    assert!(!status.proximity.local_position);
}

#[test]
fn proximity_filter_rejects_unknown_and_out_of_range_voice_before_decode() {
    let (voice_tx, mut voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    );
    engine.set_source_policy(BTreeMap::new(), false);
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let now = Instant::now();
    let mut nonce = 0;
    let mut receive = |engine: &mut Engine, message: Vec<u8>, incoming: bool| {
        nonce += 1;
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((message.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(message);
        let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
        engine.receive_packet(
            connection.clone(),
            incoming,
            &packet,
            &bytes,
            now,
            true,
            false,
        );
    };

    let speaker_id: Arc<str> = engine.speaker_id(1, 0, 7, 1).into();
    receive(&mut engine, event_12(Some(7), [20.0, 0.0, 0.0]), true);
    engine.voice(
        Arc::clone(&speaker_id),
        VoicePacket {
            actor: 7,
            sequence: 1,
            opus: vec![255; 1275],
        },
        None,
        now,
    );
    receive(&mut engine, event_12(None, [0.0, 0.0, 0.0]), false);
    engine.voice(
        Arc::clone(&speaker_id),
        VoicePacket {
            actor: 7,
            sequence: 2,
            opus: vec![255; 1275],
        },
        None,
        now,
    );
    receive(&mut engine, event_12_at(Some(7), 1, [5.0, 0.0, 0.0]), true);
    for sequence in [3, 4] {
        engine.voice(
            Arc::clone(&speaker_id),
            VoicePacket {
                actor: 7,
                sequence,
                opus: vec![255; 1275],
            },
            None,
            now,
        );
    }

    assert!(engine.media.tracks.is_empty());
    let status = status.lock().unwrap();
    assert!(status.proximity.local_position);
    assert_eq!(status.proximity.blocked_players.lock().unwrap().len(), 1);
    assert_eq!(status.proximity.unknown_packets, 1);
    assert_eq!(status.proximity.excluded_packets, 1);
    assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Speaker(_))));
    assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Excluded(_))));
    assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Admitted(_))));
    assert!(voice_rx.try_recv().is_err());
}

fn event_12(actor: Option<u8>, [x, y, z]: [f32; 3]) -> Vec<u8> {
    event_12_at(actor, 0, [x, y, z])
}

fn event_12_at(actor: Option<u8>, tick: u32, [x, y, z]: [f32; 3]) -> Vec<u8> {
    let mut payload = tick.to_le_bytes().to_vec();
    payload.extend([0x47, 0x33]);
    payload.extend_from_slice(&x.to_le_bytes());
    payload.extend_from_slice(&y.to_le_bytes());
    payload.extend_from_slice(&z.to_le_bytes());
    let mut message = if actor.is_some() {
        vec![0xf3, 4, 12, 2, 245, 0x43]
    } else {
        vec![0xf3, 2, 0xfd, 2, 244, 11, 12, 245, 0x43]
    };
    message.push(payload.len() as u8);
    message.extend(payload);
    if let Some(actor) = actor {
        message.extend([254, 11, actor]);
    }
    message
}

#[test]
fn chatbox_without_audio_preserves_identity_suppresses_refreshes_and_invalidates_departures() {
    use crate::vrchat_chatbox::ChatboxEvent;
    let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(64);
    let (voice_tx, mut voice_rx) = tokio::sync::mpsc::channel(8);
    let mut output = super::super::session::Outputs::with_voice(voice_tx);
    output.chatbox = Some(text_tx);
    let outputs = Arc::new(std::sync::Mutex::new(output));
    let status = Arc::default();
    let mut engine = Engine::new(None, 1, EventSender(Arc::clone(&outputs)), status);
    engine.set_source_policy(BTreeMap::new(), false);
    engine.reconcile_voice(std::path::Path::new("missing-opus.dll"));
    assert!(voice_rx.try_recv().is_err());
    #[cfg(windows)]
    assert!(voice_rx.is_closed());
    engine.reconcile_text();
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let now = Instant::now();
    let mut counter = 0;
    let mut receive = |engine: &mut Engine, message: Vec<u8>, incoming: bool| {
        counter += 1;
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((message.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(message);
        let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
        engine.receive_packet(
            connection.clone(),
            incoming,
            &packet,
            &bytes,
            now,
            false,
            true,
        );
    };
    let message = vec![
        0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5, b'h', b'e', b'l', b'l', b'o',
    ];
    receive(&mut engine, message.clone(), false);
    assert!(text_rx.try_recv().is_err());
    for _ in 0..6 {
        receive(&mut engine, message.clone(), true);
    }
    let mut accepted = Vec::new();
    while let Ok(event) = text_rx.try_recv() {
        if let ChatboxEvent::Message(message) = event {
            accepted.push(message);
        }
    }
    assert_eq!(accepted.len(), 1);
    assert_eq!(accepted[0].text, "hello");
    let old = accepted.remove(0);
    assert!(old.speaker.user_id.is_none());
    receive(
        &mut engine,
        super::super::names::tests::fixture(7, "Named player"),
        true,
    );
    let ChatboxEvent::Speaker(named) = text_rx.try_recv().unwrap() else {
        panic!("name update")
    };
    assert_eq!(named.id, old.speaker.id);
    assert_eq!(named.display_name.as_deref(), Some("Named player"));
    receive(&mut engine, vec![0xf3, 4, 254, 1, 254, 11, 7], true);
    assert!(!old.validity.is_current());
    receive(&mut engine, message, true);
    while let Ok(event) = text_rx.try_recv() {
        if let ChatboxEvent::Message(message) = event {
            assert_ne!(message.speaker.id, old.speaker.id);
        }
    }
    assert!(engine.media.tracks.is_empty());
    let outputs = outputs.lock().unwrap();
    assert_eq!(outputs.chatbox_status.accepted, 2);
    assert_eq!(outputs.chatbox_status.duplicates, 5);
}

#[test]
fn chatbox_only_proximity_filter_tracks_distance_and_ignores_voice_reconcile() {
    use crate::vrchat_chatbox::ChatboxEvent;
    let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(64);
    let mut output = super::super::session::Outputs::default();
    output.chatbox = Some(text_tx);
    let outputs = Arc::new(std::sync::Mutex::new(output));
    let status: SharedStatus = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    );
    engine.set_source_policy(BTreeMap::new(), false);
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let now = Instant::now();
    let mut counter = 0;
    let mut receive = |engine: &mut Engine, message: Vec<u8>, incoming: bool| {
        counter += 1;
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((message.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(message);
        let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
        engine.reconcile_voice(std::path::Path::new("unused.dll"));
        engine.reconcile_text();
        engine.receive_packet(
            connection.clone(),
            incoming,
            &packet,
            &bytes,
            now,
            false,
            true,
        );
    };
    let chatbox_message = |value: &str| {
        let mut result = vec![0xf3, 4, 43, 2, 254, 11, 7, 245, 7, value.len() as u8];
        result.extend_from_slice(value.as_bytes());
        result
    };

    receive(&mut engine, event_12(Some(7), [20.0, 0.0, 0.0]), true);
    receive(&mut engine, chatbox_message("hello"), true);
    assert!(matches!(text_rx.try_recv(), Ok(ChatboxEvent::Speaker(_))));
    assert!(text_rx.try_recv().is_err());
    assert_eq!(status.lock().unwrap().proximity.unknown_packets, 1);
    assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 0);

    let mut local_heading = event_12(None, [0.0, 0.0, 0.0]);
    local_heading[9] += 1;
    local_heading.push(0);
    receive(&mut engine, local_heading, false);
    engine.reconcile_voice(std::path::Path::new("unused.dll"));
    receive(&mut engine, chatbox_message("hello"), true);
    engine.tick(now);

    while let Ok(event) = text_rx.try_recv() {
        assert!(!matches!(event, ChatboxEvent::Message(_)));
    }
    {
        let guard = status.lock().unwrap();
        assert!(guard.proximity.local_position);
        assert!(!guard.proximity.view_enabled);
        assert!(!guard.proximity.local_view);
        assert_eq!(guard.proximity.excluded_packets, 1);
        assert_eq!(guard.players.len(), 1);
        assert_eq!(guard.players[0].distance_m, Some(20.0));
    }
    assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 0);

    receive(&mut engine, event_12_at(Some(7), 1, [5.0, 0.0, 0.0]), true);
    receive(&mut engine, chatbox_message("hello"), true);
    let accepted = std::iter::from_fn(|| text_rx.try_recv().ok())
        .filter_map(|event| match event {
            ChatboxEvent::Message(message) => Some(message.text),
            ChatboxEvent::Speaker(_) => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(accepted, vec!["hello"]);
    assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 1);

    receive(&mut engine, event_12_at(Some(7), 2, [20.0, 0.0, 0.0]), true);
    receive(&mut engine, chatbox_message("far"), true);
    assert!(text_rx.try_recv().is_err());
    assert_eq!(status.lock().unwrap().proximity.excluded_packets, 2);
    assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 1);

    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: false,
        radius_m: 10.0,
    });
    receive(&mut engine, chatbox_message("far"), true);
    let ChatboxEvent::Message(message) = text_rx.try_recv().unwrap() else {
        panic!("chatbox message after disabling proximity")
    };
    assert_eq!(message.text, "far");
    assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 2);

    outputs.lock().unwrap().chatbox.take();
    engine.reconcile_text();
    let guard = status.lock().unwrap();
    assert!(!guard.proximity.local_position);
    assert_eq!(guard.proximity.tracked_players, 0);
}

#[test]
fn player_sources_stay_off_until_the_account_is_enabled() {
    use crate::vrchat_chatbox::ChatboxEvent;
    const USER: &str = "usr_00000000-0000-4000-8000-000000000042";
    let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(64);
    let (voice_tx, mut voice_rx) = tokio::sync::mpsc::channel(8);
    let mut output = super::super::session::Outputs::with_voice(voice_tx);
    output.chatbox = Some(text_tx);
    let outputs = Arc::new(std::sync::Mutex::new(output));
    let status = Arc::default();
    let mut engine = Engine::new(None, 1, EventSender(Arc::clone(&outputs)), status);
    engine.reconcile_text();
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let now = Instant::now();
    let mut counter = 0;
    let message = || {
        vec![
            0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5, b'h', b'e', b'l', b'l', b'o',
        ]
    };
    let mut receive = |engine: &mut Engine, payload: Vec<u8>| {
        counter += 1;
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((payload.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(payload);
        let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
        engine.receive_packet(connection.clone(), true, &packet, &bytes, now, true, true);
    };
    // The allow list also silences actors whose account is still unknown.
    receive(&mut engine, message());
    while let Ok(event) = text_rx.try_recv() {
        assert!(
            !matches!(event, ChatboxEvent::Message(_)),
            "unidentified accounts stay muted"
        );
    }
    receive(
        &mut engine,
        super::super::names::tests::user_fixture(7, Some("Player"), Some(USER)),
    );
    while text_rx.try_recv().is_ok() {}
    while voice_rx.try_recv().is_ok() {}

    // A known account that was never enabled sends nothing.
    receive(&mut engine, message());
    assert!(text_rx.try_recv().is_err(), "unlisted accounts stay muted");

    engine.set_source_policy(
        BTreeMap::from([(USER.into(), PlayerSourceOverride::default())]),
        true,
    );
    receive(&mut engine, message());
    let ChatboxEvent::Message(first) = text_rx.try_recv().unwrap() else {
        panic!("chatbox message")
    };

    engine.set_source_policy(BTreeMap::new(), true);
    assert!(!first.validity.is_current());
    assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Excluded(_))));
    receive(&mut engine, message());
    assert!(text_rx.try_recv().is_err());
    assert_eq!(engine.policy.identities.len(), 1);

    engine.set_source_policy(
        BTreeMap::from([(USER.into(), PlayerSourceOverride::default())]),
        true,
    );
    receive(&mut engine, message());
    assert!(matches!(text_rx.try_recv(), Ok(ChatboxEvent::Message(_))));

    // Everyone mode keeps both sources on until an entry disables one.
    let fresh = || {
        vec![
            0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5, b'w', b'o', b'r', b'l', b'd',
        ]
    };
    engine.set_source_policy(BTreeMap::new(), false);
    receive(&mut engine, fresh());
    assert!(
        matches!(text_rx.try_recv(), Ok(ChatboxEvent::Message(_))),
        "everyone mode needs no allow entry"
    );
    engine.set_source_policy(
        BTreeMap::from([(
            USER.into(),
            PlayerSourceOverride {
                chatbox_disabled: true,
                voice_disabled: false,
            },
        )]),
        false,
    );
    receive(&mut engine, fresh());
    assert!(
        text_rx.try_recv().is_err(),
        "an explicit rule still mutes its source"
    );
}

#[test]
#[ignore = "Requires VRCS_TEST_CAPTURE, VRCS_TEST_PHOTON_KEY and VRCS_TEST_OPUS_DLL"]
fn replay_local_capture_maps_names_to_actual_connection_tracks() {
    use std::io::BufRead;
    let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
    let secret = zeroize::Zeroizing::new(std::env::var("VRCS_TEST_PHOTON_KEY").unwrap());
    let key = zeroize::Zeroizing::new(super::super::replay_tests::hex(&secret));
    let key = SessionKey::new(key.as_slice().try_into().unwrap());
    let file = std::io::BufReader::new(
        std::fs::File::open(std::env::var("VRCS_TEST_CAPTURE").unwrap()).unwrap(),
    );
    let (tx, _rx) = tokio::sync::mpsc::channel(2048);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(opus, 0, tx, status);
    let mut heard = HashSet::new();
    let mut named = HashSet::new();
    let mut authenticated = 0;
    for line in file.lines() {
        let line = line.unwrap();
        let parts: Vec<_> = line.split(',').collect();
        if parts.len() != 3 {
            continue;
        }
        let packet = super::super::replay_tests::hex(parts[2].trim());
        let Some(plain) = key.decrypt(&packet) else {
            continue;
        };
        authenticated += 1;
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: packet[3..7].try_into().unwrap(),
        };
        engine.receive(connection, parts[0] == "S", &packet, &plain, Instant::now());
        heard.extend(engine.media.tracks.keys().cloned());
        named.extend(
            engine
                .policy
                .identities
                .values()
                .filter(|speaker| speaker.display_name.is_some())
                .map(|speaker| speaker.id.clone()),
        );
    }
    assert!(authenticated >= 2);
    assert!(!named.is_empty());
    assert!(
        heard.is_subset(&named),
        "Every speaking track must match a name on its own connection and generation"
    );
    println!(
        "authenticated={authenticated} speaking_tracks={} named_tracks={}",
        heard.len(),
        named.len()
    );
}

#[test]
#[ignore = "Requires VRCS_TEST_OPUS_DLL"]
fn selection_discovers_every_track_without_decoding_unselected_audio() {
    let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
    let tone = opus.test_tone(440.0, 1).remove(0);
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(opus, 0, tx, Arc::clone(&status));
    let now = Instant::now();
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    engine.set_source_policy(BTreeMap::new(), true);
    for actor in 1..=2 {
        let bytes = protocol::voice_fixture(actor, 1, &[255; 1275]);
        let packet = super::super::crypto::seal(&[3; 32], u64::from(actor), &bytes);
        engine.receive(connection.clone(), true, &packet, &bytes, now);
    }
    engine.tick(now + Duration::from_millis(100));
    assert!(engine.media.tracks.is_empty());
    assert_eq!(status.lock().unwrap().decode_errors, 0);
    assert_eq!(status.lock().unwrap().pcm_frames, 0);
    let players = status.lock().unwrap().players.clone();
    assert_eq!(players.len(), 2);
    assert!(players.iter().all(|player| player.selected));
    let first = players[0].speaker.id.clone();
    let user_id = "usr_00000000-0000-4000-8000-000000000001";
    engine.set_source_policy(
        BTreeMap::from([(user_id.into(), PlayerSourceOverride::default())]),
        true,
    );
    let message =
        super::super::names::tests::user_fixture(1, Some("Selected player"), Some(user_id));
    let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
    bytes.extend((message.len() as u32 + 12).to_be_bytes());
    bytes.extend([0; 4]);
    bytes.extend(message);
    let packet = super::super::crypto::seal(&[3; 32], 8, &bytes);
    engine.receive(connection.clone(), true, &packet, &bytes, now);
    for actor in 1..=2 {
        let bytes = protocol::voice_fixture(actor, 2, &tone);
        let packet = super::super::crypto::seal(&[3; 32], 10 + u64::from(actor), &bytes);
        engine.receive(connection.clone(), true, &packet, &bytes, now);
    }
    engine.tick(now + Duration::from_millis(100));
    let mut frames = 0;
    while let Ok(event) = rx.try_recv() {
        if let AudioEvent::Frame { speaker, .. } = event {
            assert_eq!(speaker.id, first);
            frames += 1;
        }
    }
    assert!(frames > 0);
    engine.set_source_policy(BTreeMap::new(), true);
    engine.tick(now + Duration::from_millis(200));
    assert!(engine.media.tracks.is_empty());
    assert_eq!(status.lock().unwrap().decode_errors, 0);
    assert_eq!(status.lock().unwrap().players.len(), 2);
}

#[test]
#[ignore = "Requires VRCS_TEST_OPUS_DLL"]
fn saved_user_selection_follows_new_tracks_and_blocks_unknown_or_same_named_accounts() {
    let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
    let tone = opus.test_tone(440.0, 1).remove(0);
    let user = "usr_00000000-0000-4000-8000-000000000007";
    let other = "usr_00000000-0000-4000-8000-000000000008";
    let config = PlayerAudioConfig {
        source_overrides: BTreeMap::from([(user.into(), PlayerSourceOverride::default())]),
        ..Default::default()
    };
    let saved = serde_json::to_string(&config).unwrap();
    let mut track_ids = HashSet::new();
    for actor in [7, 23] {
        let restored: PlayerAudioConfig = serde_json::from_str(&saved).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(Arc::clone(&opus), 0, tx, Arc::clone(&status));
        engine.set_source_policy(
            restored.source_overrides,
            restored.source_mode != "everyone",
        );
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [actor; 4],
        };
        let now = Instant::now();
        let mut nonce = 0;
        let mut send = |engine: &mut Engine, bytes: Vec<u8>| {
            nonce += 1;
            let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
            engine.receive(connection.clone(), true, &packet, &bytes, now);
        };
        let property = |user_id: Option<&str>| {
            let message =
                super::super::names::tests::user_fixture(actor, Some("Same name"), user_id);
            let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
            bytes.extend((message.len() as u32 + 12).to_be_bytes());
            bytes.extend([0; 4]);
            bytes.extend(message);
            bytes
        };
        send(&mut engine, property(None));
        send(
            &mut engine,
            protocol::voice_fixture(u16::from(actor), 1, &[255; 1275]),
        );
        assert!(
            engine.media.tracks.is_empty(),
            "a name without a user ID cannot authorize audio"
        );
        send(&mut engine, property(Some(other)));
        send(
            &mut engine,
            protocol::voice_fixture(u16::from(actor), 2, &[255; 1275]),
        );
        assert!(
            engine.media.tracks.is_empty(),
            "the same display name cannot authorize another account"
        );
        send(&mut engine, property(Some(user)));
        send(
            &mut engine,
            protocol::voice_fixture(u16::from(actor), 3, &tone),
        );
        engine.tick(now + Duration::from_millis(100));
        let mut frames = 0;
        while let Ok(event) = rx.try_recv() {
            if let AudioEvent::Frame { speaker, .. } = event {
                assert_eq!(speaker.user_id.as_deref(), Some(user));
                track_ids.insert(speaker.id);
                frames += 1;
            }
        }
        assert!(
            frames > 0,
            "the saved account is enabled under its new actor and capture session"
        );
        send(&mut engine, property(Some(other)));
        send(
            &mut engine,
            protocol::voice_fixture(u16::from(actor), 4, &[255; 1275]),
        );
        engine.tick(now + Duration::from_millis(200));
        assert!(
            engine.media.tracks.is_empty(),
            "actor reuse by another account closes the old decoder"
        );
        assert_eq!(status.lock().unwrap().decode_errors, 0);
        while let Ok(event) = rx.try_recv() {
            assert!(!matches!(event, AudioEvent::Frame { .. }));
        }
    }
    assert_eq!(
        track_ids.len(),
        2,
        "persistent selection must not merge runtime audio tracks"
    );
}

#[test]
#[ignore = "Requires VRCS_TEST_OPUS_DLL"]
fn same_room_restart_preserves_track_identity_and_names_but_membership_change_does_not() {
    let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(Arc::clone(&opus), 0, tx.clone(), Arc::clone(&status));
    let now = Instant::now();
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let user_id = "usr_00000000-0000-4000-8000-000000000007";
    let message = super::super::names::tests::user_fixture(7, Some("Track name"), Some(user_id));
    let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
    bytes.extend((message.len() as u32 + 12).to_be_bytes());
    bytes.extend([0; 4]);
    bytes.extend(message);
    let packet = super::super::crypto::seal(&[3; 32], 1, &bytes);
    engine.receive(connection.clone(), true, &packet, &bytes, now);
    let identity = engine.policy.identities.values().next().unwrap().clone();
    let owner = ProcessIdentity {
        pid: 12,
        created: 34,
    };
    let cache = SessionCache::default();
    *cache.room.lock().unwrap() = Some(engine.take_metadata(owner, 100));
    let mut resumed = Engine::new(Arc::clone(&opus), 0, tx.clone(), Arc::clone(&status));
    resumed.restore_room(&cache, owner, 100);
    resumed.set_source_policy(
        BTreeMap::from([(user_id.into(), PlayerSourceOverride::default())]),
        true,
    );
    let tone = opus.test_tone(440.0, 1).remove(0);
    let bytes = protocol::voice_fixture(7, 1, &tone);
    let packet = super::super::crypto::seal(&[3; 32], 2, &bytes);
    resumed.receive(connection, true, &packet, &bytes, now);
    resumed.tick(now + Duration::from_millis(100));
    let mut found = false;
    while let Ok(event) = rx.try_recv() {
        if let AudioEvent::Frame { speaker, .. } = event {
            assert_eq!(speaker, identity);
            found = true;
        }
    }
    assert!(found);
    *cache.room.lock().unwrap() = Some(resumed.take_metadata(owner, 100));
    let mut changed = Engine::new(opus, 0, tx, status);
    changed.restore_room(&cache, owner, 101);
    assert!(changed.policy.identities.is_empty());
    assert!(changed.protocol.flows.is_empty());
}

#[tokio::test]
#[ignore = "Requires VRChat to be closed; starts only the local waiting worker"]
async fn native_capture_can_start_stop_and_restart_before_vrchat() {
    let game = crate::vrchat_process::game().unwrap();
    assert!(
        game.is_none(),
        "Close the active VRChat process first: {game:?}"
    );
    let cache = Arc::new(SessionCache::default());
    for _ in 0..2 {
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let (sender, events) = tokio::sync::mpsc::channel(2048);
        let capture = start(
            PlayerAudioConfig::default(),
            Arc::clone(&status),
            Arc::new(std::sync::Mutex::new(
                super::super::session::Outputs::with_voice(sender),
            )),
            Arc::clone(&cache),
            Arc::new(std::sync::RwLock::new(crate::config::AppConfig::default())),
            VrchatLog::default(),
            crate::room_context::RoomContextStore::default().network_publisher(),
        )
        .unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!events.is_closed());
        assert_eq!(status.lock().unwrap().phase, "waiting_game");
        let stopping = Instant::now();
        capture.shutdown().await;
        assert!(stopping.elapsed() < Duration::from_secs(1));
        assert_eq!(status.lock().unwrap().phase, "stopped");
    }
}

#[test]
fn waiting_for_game_is_cancellable_and_absence_is_not_a_start_failure() {
    let stop = AtomicBool::new(false);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let begin = Instant::now();
    let absent = wait_for_game(&stop, &status, || {
        assert_eq!(status.lock().unwrap().phase, "waiting_game");
        stop.store(true, Ordering::Relaxed);
        Ok(None)
    })
    .unwrap();
    assert!(absent.is_none());
    assert!(begin.elapsed() < Duration::from_millis(100));
    stop.store(false, Ordering::Relaxed);
    let mut polls = 0;
    let owner = ProcessIdentity {
        pid: 42,
        created: 7,
    };
    let game = wait_for_game(&stop, &status, || {
        polls += 1;
        Ok((polls == 2).then(|| (owner, "test/VRChat.exe".into())))
    })
    .unwrap()
    .unwrap();
    assert_eq!(game.0, owner);
    assert_eq!(polls, 2);
}

#[test]
#[ignore = "Requires VRCS_TEST_OPUS_DLL"]
fn unlimited_capture_emits_pcm_for_more_than_eight_players() {
    let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
    let tone = opus.test_tone(440.0, 1).remove(0);
    for (limit, expected) in [(0, 12), (4, 4)] {
        let (tx, mut rx) = tokio::sync::mpsc::channel(2048);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(Arc::clone(&opus), limit, tx, Arc::clone(&status));
        let now = Instant::now();
        for actor in 1..=12 {
            let connection = Connection {
                local: "127.0.0.1:42000".parse().unwrap(),
                remote: "127.0.0.2:27002".parse().unwrap(),
                challenge: [1; 4],
            };
            let bytes = protocol::voice_fixture(actor, 1, &tone);
            let packet = super::super::crypto::seal(&[3; 32], u64::from(actor), &bytes);
            engine.receive(connection, true, &packet, &bytes, now);
        }
        engine.tick(now + Duration::from_millis(100));
        assert_eq!(status.lock().unwrap().active_players, expected);
        let mut ids = HashSet::new();
        while let Ok(event) = rx.try_recv() {
            if let AudioEvent::Frame {
                speaker, samples, ..
            } = event
            {
                assert_eq!(samples.len(), 512);
                ids.insert(speaker.id);
            }
        }
        assert_eq!(ids.len(), expected);
    }
}

#[test]
fn acquisition_starts_without_fixed_wait_and_rekeys_only_for_fresh_distinct_samples() {
    let now = Instant::now();
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let packet = |counter| super::super::crypto::seal(&[3; 32], counter, b"sample packet");
    let mut pending = VecDeque::from([
        (connection.clone(), true, packet(1), now),
        (connection.clone(), true, packet(2), now),
    ]);
    assert_eq!(acquisition_samples(&pending, now, None).len(), 2);
    assert!(acquisition_samples(&pending, now, Some(now)).is_empty());
    let before = now - Duration::from_millis(400);
    assert_eq!(acquisition_samples(&pending, now, Some(before)).len(), 2);
    pending[1].2 = packet(1);
    assert_eq!(acquisition_samples(&pending, now, Some(before)).len(), 1);
    pending[1].2 = packet(2);
    pending[0].3 = before - Duration::from_millis(1);
    assert_eq!(acquisition_samples(&pending, now, Some(before)).len(), 1);
    pending[0].3 = now;
    pending[1].0.challenge = [2; 4];
    assert_eq!(acquisition_samples(&pending, now, None).len(), 1);
    assert!(acquisition_samples(&pending, now + Duration::from_secs(3), None).is_empty());
}
use std::path::Path;

#[test]
#[ignore = "Requires VRCS_TEST_OPUS_DLL"]
fn player_names_arrive_late_survive_idle_and_do_not_cross_worlds_or_reused_actors() {
    let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
    let tone = opus.test_tone(440.0, 1).remove(0);
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(opus, 4, tx, status);
    let now = Instant::now();
    let connection = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let wrap = |message: &[u8]| {
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((message.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(message);
        bytes
    };
    let mut counter = 0;
    let mut receive = |engine: &mut Engine, bytes: Vec<u8>, incoming: bool, voice: bool| {
        counter += 1;
        let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
        engine.receive_packet(
            connection.clone(),
            incoming,
            &packet,
            &bytes,
            now,
            voice,
            true,
        );
    };
    receive(
        &mut engine,
        protocol::voice_fixture(1, 1, &tone),
        true,
        true,
    );
    let old = engine.media.tracks.values().next().unwrap().speaker.clone();
    assert_eq!(old.display_name, None);
    let AudioEvent::Speaker(discovered) = rx.try_recv().unwrap() else {
        panic!("initial track discovery")
    };
    assert_eq!(discovered, old);
    // Buffered metadata remains useful even when its audio is too old.
    receive(
        &mut engine,
        wrap(&super::super::names::tests::fixture(1, "玩家 A")),
        true,
        false,
    );
    let AudioEvent::Speaker(named) = rx.try_recv().unwrap() else {
        panic!("name update")
    };
    assert_eq!(named.id, old.id);
    assert_eq!(named.display_name.as_deref(), Some("玩家 A"));
    engine.tick(now + Duration::from_secs(20));
    while rx.try_recv().is_ok() {}
    receive(
        &mut engine,
        protocol::voice_fixture(1, 2, &tone),
        true,
        true,
    );
    assert_eq!(engine.media.tracks.values().next().unwrap().speaker, named);
    receive(
        &mut engine,
        wrap(&[0xf3, 4, 254, 1, 254, 11, 1]),
        true,
        false,
    );
    receive(
        &mut engine,
        wrap(&super::super::names::tests::fixture(1, "玩家 B")),
        true,
        false,
    );
    receive(
        &mut engine,
        protocol::voice_fixture(1, 3, &tone),
        true,
        true,
    );
    let replacement = engine.media.tracks.values().next().unwrap().speaker.clone();
    assert_ne!(replacement.id, named.id);
    assert_eq!(replacement.display_name.as_deref(), Some("玩家 B"));
    let mut join = vec![0xf3, 2, 226];
    join.extend(b"wrld_01234567-0123-0123-0123-012345678901:123");
    receive(&mut engine, wrap(&join), false, false);
    assert!(engine.media.tracks.is_empty());
    receive(
        &mut engine,
        protocol::voice_fixture(1, 4, &tone),
        true,
        true,
    );
    let next_world = &engine.media.tracks.values().next().unwrap().speaker;
    assert_ne!(next_world.id, replacement.id);
    assert_eq!(next_world.display_name, None);
}

#[test]
#[ignore = "Requires VRCS_TEST_OPUS_DLL"]
fn native_realtime_pcm_is_separate_contiguous_and_expires() {
    let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
    let frequencies = [440.0, 880.0, 1320.0];
    let tones: Vec<_> = frequencies.iter().map(|f| opus.test_tone(*f, 64)).collect();
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(opus, 3, tx, Arc::clone(&status));
    let start = Instant::now();
    let secret = [3; 32];
    let key = SessionKey::new(&secret);
    let mut streams: HashMap<String, (u64, Vec<f32>)> = HashMap::new();
    for step in 0..80 {
        let now = start + Duration::from_millis(step * 20);
        if step < 64 {
            for (track, tone) in tones.iter().enumerate() {
                // Actor 1 in a second connection must get a separate identity.
                let connection = Connection {
                    local: "127.0.0.1:42000".parse().unwrap(),
                    remote: "127.0.0.2:27002".parse().unwrap(),
                    challenge: [if track == 2 { 2 } else { 1 }; 4],
                };
                let actor = if track == 1 { 2 } else { 1 };
                let plaintext = protocol::voice_fixture(
                    actor,
                    (65520u16).wrapping_add(step as u16),
                    &tone[step as usize],
                );
                let packet =
                    super::super::crypto::seal(&secret, step * 3 + track as u64, &plaintext);
                let decoded = key.decrypt(&packet).unwrap();
                engine.receive(connection.clone(), true, &packet, &decoded, now);
                // Duplicate capture from overlapping adapters must be harmless.
                engine.receive(connection, true, &packet, &decoded, now);
            }
        }
        engine.tick(now);
        while let Ok(event) = rx.try_recv() {
            if let AudioEvent::Frame {
                speaker,
                samples,
                position,
            } = event
            {
                assert_eq!(samples.len(), 512);
                let stream = streams
                    .entry(speaker.id)
                    .or_insert((speaker.index, Vec::new()));
                assert_eq!(position, stream.1.len() as u64);
                stream.1.extend(samples);
            }
        }
    }
    assert_eq!(streams.len(), 3);
    for (index, samples) in streams.values() {
        let samples = &samples[1600..16000];
        let power = |frequency: f32| {
            let (sin, cos) =
                samples
                    .iter()
                    .enumerate()
                    .fold((0.0f32, 0.0f32), |(s, c), (i, value)| {
                        let phase = std::f32::consts::TAU * frequency * i as f32 / 16_000.0;
                        (s + value * phase.sin(), c + value * phase.cos())
                    });
            sin.hypot(cos)
        };
        let own = power(frequencies[*index as usize]);
        assert!(own > 100.0);
        for (other, frequency) in frequencies.iter().enumerate() {
            if other != *index as usize {
                assert!(own > 10.0 * power(*frequency));
            }
        }
    }
    assert_eq!(status.lock().unwrap().decode_errors, 0);
    assert_eq!(status.lock().unwrap().dropped_frames, 0);
    engine.tick(start + Duration::from_secs(20));
    assert_eq!(status.lock().unwrap().active_players, 0);
    assert_eq!(
        (0..3)
            .filter(|_| matches!(rx.try_recv(), Ok(AudioEvent::Idle(_))))
            .count(),
        3
    );
    // Idle decoder retirement must not look like a departure, but changing
    // world must still close all warm recognition sessions.
    engine.clear();
    assert_eq!(
        (0..3)
            .filter(|_| matches!(rx.try_recv(), Ok(AudioEvent::Closed(_))))
            .count(),
        3
    );
}

#[test]
fn chatbox_self_match_marks_own_speech_and_bypasses_other_player_gates() {
    use crate::vrchat_chatbox::ChatboxEvent;
    let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(16);
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let mut output = super::super::session::Outputs::with_voice(voice_tx);
    output.chatbox = Some(text_tx);
    let outputs = Arc::new(std::sync::Mutex::new(output));
    let mut engine = Engine::new(None, 1, EventSender(outputs), Arc::default());
    engine.reconcile_text();
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine.set_self_player_id("  Dreaminko ".into());

    let now = Instant::now();
    let self_by_name = SpeakerIdentity {
        id: "vrc:self-name".into(),
        index: 0,
        display_name: Some("dreaminko".into()),
        user_id: Some("usr_00000000-0000-4000-8000-000000000001".into()),
    };
    engine.text(self_by_name.clone(), "own msg".into(), now);
    assert!(matches!(
        text_rx.try_recv(),
        Ok(ChatboxEvent::Message(msg)) if msg.text == "own msg" && msg.is_self
    ));

    engine.set_self_player_id("usr_00000000-0000-4000-8000-000000000001".into());
    engine.text(self_by_name.clone(), "own uid msg".into(), now);
    assert!(matches!(
        text_rx.try_recv(),
        Ok(ChatboxEvent::Message(msg)) if msg.text == "own uid msg" && msg.is_self
    ));

    engine.set_proximity(crate::config::PlayerProximityConfig::default());
    engine.set_source_policy(BTreeMap::new(), false);
    let other = SpeakerIdentity {
        id: "vrc:other".into(),
        index: 1,
        display_name: Some("Alice".into()),
        user_id: Some("usr_00000000-0000-4000-8000-000000000002".into()),
    };
    engine.text(other, "other msg".into(), now);
    assert!(matches!(
        text_rx.try_recv(),
        Ok(ChatboxEvent::Message(msg)) if msg.text == "other msg" && !msg.is_self
    ));

    engine.set_self_player_id("".into());
    engine.text(self_by_name, "non-self when cleared".into(), now);
    assert!(matches!(
        text_rx.try_recv(),
        Ok(ChatboxEvent::Message(msg)) if msg.text == "non-self when cleared" && !msg.is_self
    ));
}

fn photon_datagram(message: &[u8]) -> Vec<u8> {
    let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
    bytes.extend((message.len() as u32 + 12).to_be_bytes());
    bytes.extend([0; 4]);
    bytes.extend(message);
    bytes
}

fn joined_world_message(world: &str) -> Vec<u8> {
    let mut message = vec![0xf3, 2, 226];
    message.extend_from_slice(world.as_bytes());
    message
}

#[test]
fn leaving_world_clears_roster_blocks_departed_packets_and_rejoin_same_instance_publishes_only_new_players()
 {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
    let now = Instant::now();
    let mut nonce = 0u64;
    let mut send = |engine: &mut Engine, conn: &Connection, incoming: bool, message: Vec<u8>| {
        nonce += 1;
        let bytes = photon_datagram(&message);
        let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
        engine.receive_packet(conn.clone(), incoming, &packet, &bytes, now, true, true);
    };
    let conn_a = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let instance_a = "wrld_00000000-0000-4000-8000-000000000001:instA";
    let alice_uid = "usr_00000000-0000-4000-8000-000000000001";
    let bob_uid = "usr_00000000-0000-4000-8000-000000000002";

    send(
        &mut engine,
        &conn_a,
        false,
        joined_world_message(instance_a),
    );
    send(
        &mut engine,
        &conn_a,
        true,
        super::super::names::tests::user_fixture(7, Some("Alice"), Some(alice_uid)),
    );
    send(
        &mut engine,
        &conn_a,
        true,
        super::super::names::tests::user_fixture(8, Some("Bob"), Some(bob_uid)),
    );
    engine.tick(now);
    let names: Vec<_> = status
        .lock()
        .unwrap()
        .players
        .iter()
        .filter_map(|p| p.speaker.display_name.clone())
        .collect();
    assert_eq!(names, vec!["Alice", "Bob"]);

    // Leaving world clears published roster and identities.
    engine.set_world_ready(false, false);
    engine.tick(now);
    assert!(status.lock().unwrap().players.is_empty());
    assert!(engine.policy.identities.is_empty());

    // Delayed inbound packets from the departed room must be ignored.
    send(
        &mut engine,
        &conn_a,
        true,
        super::super::names::tests::user_fixture(8, Some("Bob"), Some(bob_uid)),
    );
    engine.tick(now);
    assert!(engine.policy.identities.is_empty());
    assert!(status.lock().unwrap().players.is_empty());

    // Rejoining the exact same instance while world_ready == false keeps roster hidden during load.
    let conn_b = Connection {
        local: "127.0.0.1:42001".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [2; 4],
    };
    send(
        &mut engine,
        &conn_b,
        false,
        joined_world_message(instance_a),
    );
    send(
        &mut engine,
        &conn_b,
        true,
        super::super::names::tests::user_fixture(3, Some("Alice"), Some(alice_uid)),
    );
    engine.tick(now);
    assert!(status.lock().unwrap().players.is_empty());

    // Once world_ready becomes true, only Alice from the new session appears.
    engine.set_world_ready(true, false);
    engine.tick(now);
    let names: Vec<_> = status
        .lock()
        .unwrap()
        .players
        .iter()
        .filter_map(|p| p.speaker.display_name.clone())
        .collect();
    assert_eq!(names, vec!["Alice"]);
}

#[test]
fn fast_join_before_log_poll_preserves_new_instance_and_rejoin_same_world_clears_old_flow() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
    let now = Instant::now();
    let mut nonce = 0u64;
    let mut send = |engine: &mut Engine, conn: &Connection, incoming: bool, message: Vec<u8>| {
        nonce += 1;
        let bytes = photon_datagram(&message);
        let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
        engine.receive_packet(conn.clone(), incoming, &packet, &bytes, now, true, true);
    };
    let conn_a = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let instance_a = "wrld_00000000-0000-4000-8000-000000000001:instA";
    send(
        &mut engine,
        &conn_a,
        false,
        joined_world_message(instance_a),
    );
    send(
        &mut engine,
        &conn_a,
        true,
        super::super::names::tests::user_fixture(
            7,
            Some("Alice"),
            Some("usr_00000000-0000-4000-8000-000000000001"),
        ),
    );
    send(
        &mut engine,
        &conn_a,
        true,
        super::super::names::tests::user_fixture(
            8,
            Some("Bob"),
            Some("usr_00000000-0000-4000-8000-000000000002"),
        ),
    );
    engine.tick(now);
    assert_eq!(status.lock().unwrap().players.len(), 2);

    // Outbound JoinGame for a new connection (even targeting the same instance) arrives before the log poll sees InstanceLeaving/Joining.
    let conn_b = Connection {
        local: "127.0.0.1:42001".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [2; 4],
    };
    send(
        &mut engine,
        &conn_b,
        false,
        joined_world_message(instance_a),
    );
    send(
        &mut engine,
        &conn_b,
        true,
        super::super::names::tests::user_fixture(
            5,
            Some("Charlie"),
            Some("usr_00000000-0000-4000-8000-000000000003"),
        ),
    );
    // Delayed packet on old connection A must be rejected now.
    send(
        &mut engine,
        &conn_a,
        true,
        super::super::names::tests::user_fixture(
            9,
            Some("Ghost"),
            Some("usr_00000000-0000-4000-8000-000000000004"),
        ),
    );
    engine.tick(now);
    let names: Vec<_> = status
        .lock()
        .unwrap()
        .players
        .iter()
        .filter_map(|p| p.speaker.display_name.clone())
        .collect();
    assert_eq!(names, vec!["Charlie"]);

    // Log poll then catches up with world_ready=false while loading; Charlie's identity is retained until world_ready=true, while published roster is hidden during load.
    engine.set_world_ready(false, false);
    engine.tick(now);
    assert!(status.lock().unwrap().players.is_empty());
    assert_eq!(engine.policy.identities.len(), 1);

    engine.set_world_ready(true, false);
    engine.tick(now);
    let names: Vec<_> = status
        .lock()
        .unwrap()
        .players
        .iter()
        .filter_map(|p| p.speaker.display_name.clone())
        .collect();
    assert_eq!(names, vec!["Charlie"]);
}

#[test]
fn session_token_change_without_join_packet_clears_stale_roster() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
    let now = Instant::now();
    let conn = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let bytes = photon_datagram(&super::super::names::tests::user_fixture(
        7,
        Some("Alice"),
        Some("usr_00000000-0000-4000-8000-000000000001"),
    ));
    let packet = super::super::crypto::seal(&[3; 32], 1, &bytes);
    engine.receive_packet(conn, true, &packet, &bytes, now, true, true);
    engine.tick(now);
    assert_eq!(status.lock().unwrap().players.len(), 1);

    engine.set_world_ready(true, true);
    engine.tick(now);
    assert!(status.lock().unwrap().players.is_empty());
    assert!(engine.policy.identities.is_empty());
}

#[test]
fn rejoining_user_id_on_new_actor_retires_stale_actor_from_roster() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
    let now = Instant::now();
    let conn = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let uid = "usr_00000000-0000-4000-8000-000000000001";
    for (nonce, actor, name) in [(1u64, 7u8, "Alice"), (2u64, 9u8, "Alice")] {
        let bytes = photon_datagram(&super::super::names::tests::user_fixture(
            actor,
            Some(name),
            Some(uid),
        ));
        let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
        engine.receive_packet(conn.clone(), true, &packet, &bytes, now, true, true);
    }
    engine.tick(now);
    let players = status.lock().unwrap().players.clone();
    assert_eq!(players.len(), 1);
    assert_eq!(engine.policy.identities.len(), 1);
    assert!(players[0].speaker.id.contains(":9:"));
}

#[test]
fn self_player_is_excluded_from_published_roster_while_chatbox_self_detection_works() {
    use crate::vrchat_chatbox::ChatboxEvent;
    let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(16);
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
    let mut output = super::super::session::Outputs::with_voice(voice_tx);
    output.chatbox = Some(text_tx);
    let outputs = Arc::new(std::sync::Mutex::new(output));
    let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
    let mut engine = Engine::new(None, 0, EventSender(outputs), Arc::clone(&status));
    engine.reconcile_text();
    engine.set_self_player_id("Dreaminko".into());

    let now = Instant::now();
    let conn = Connection {
        local: "127.0.0.1:42000".parse().unwrap(),
        remote: "127.0.0.2:27002".parse().unwrap(),
        challenge: [1; 4],
    };
    let mut nonce = 0u64;
    for (actor, name, uid) in [
        (7u8, "Dreaminko", "usr_00000000-0000-4000-8000-000000000001"),
        (8u8, "Alice", "usr_00000000-0000-4000-8000-000000000002"),
    ] {
        nonce += 1;
        let bytes = photon_datagram(&super::super::names::tests::user_fixture(
            actor,
            Some(name),
            Some(uid),
        ));
        let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
        engine.receive_packet(conn.clone(), true, &packet, &bytes, now, true, true);
    }
    engine.tick(now);

    let names: Vec<_> = status
        .lock()
        .unwrap()
        .players
        .iter()
        .filter_map(|p| p.speaker.display_name.clone())
        .collect();
    assert_eq!(names, vec!["Alice"]);

    let self_identity = engine
        .policy
        .identities
        .values()
        .find(|s| s.display_name.as_deref() == Some("Dreaminko"))
        .unwrap()
        .clone();
    engine.text(self_identity, "hello".into(), now);
    let mut got_self_message = false;
    while let Ok(event) = text_rx.try_recv() {
        if let ChatboxEvent::Message(msg) = event {
            assert!(msg.is_self);
            got_self_message = true;
        }
    }
    assert!(got_self_message);

    engine.set_self_player_id("".into());
    engine.tick(now);
    assert_eq!(status.lock().unwrap().players.len(), 2);
}

#[test]
fn asymmetric_nat_or_virtual_nic_ips_share_flow_for_positions_and_dedup() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    );
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });
    let outbound_conn = Connection {
        local: "198.18.0.1:42000".parse().unwrap(),
        remote: "198.18.0.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };
    let inbound_conn = Connection {
        local: "192.168.1.5:42000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };
    let now = Instant::now();
    let mut heading = event_12_at(None, 10, [0.0, 0.0, 0.0]);
    heading[9] += 1;
    heading.push(0); // east-facing 90-degree yaw
    let out_bytes = photon_datagram(&heading);
    let out_packet = super::super::crypto::seal(&[3; 32], 1, &out_bytes);
    let in_bytes = photon_datagram(&event_12_at(Some(7), 10, [6.0, 0.0, 0.0]));
    let in_packet = super::super::crypto::seal(&[3; 32], 2, &in_bytes);

    engine.batch.cached_outputs = (true, false, false);
    engine.batch.batching = true;
    engine.note_captured_packet(false);
    engine.receive_packet(
        outbound_conn.clone(),
        false,
        &out_packet,
        &out_bytes,
        now,
        true,
        false,
    );
    engine.note_captured_packet(true);
    engine.receive_packet(
        inbound_conn.clone(),
        true,
        &in_packet,
        &in_bytes,
        now,
        true,
        false,
    );
    // Duplicate observation of the exact same inbound packet on another interface IP
    // must be deduplicated within the shared flow instead of creating a second flow.
    engine.receive_packet(outbound_conn, true, &in_packet, &in_bytes, now, true, false);
    engine.end_batch(now);
    engine.tick(now + Duration::from_millis(250));

    assert_eq!(engine.protocol.flows.len(), 1);
    let guard = status.lock().unwrap();
    assert!(guard.proximity.local_position);
    assert!(guard.proximity.local_view);
    assert_eq!(guard.proximity.tracked_players, 1);
    assert_eq!(guard.proximity.in_view_players, 1);
    assert_eq!(guard.captured_packets, 2);
    assert_eq!(guard.captured_inbound_packets, 1);
    assert_eq!(guard.captured_outbound_packets, 1);
    assert_eq!(guard.decrypted_outbound_packets, 1);
    assert_eq!(guard.decrypted_inbound_packets, 2);
    assert_eq!(guard.decrypted_packets, 3);
}

#[test]
fn enhanced_capture_mode_correlates_rewritten_outbound_port_by_challenge() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    )
    .with_enhanced_capture_mode(true);
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });

    let inbound_conn = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };
    let rewritten_outbound_conn = Connection {
        local: "192.168.1.5:61234".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };

    let now = Instant::now();
    let in_bytes = photon_datagram(&event_12_at(Some(7), 10, [6.0, 0.0, 0.0]));
    let in_packet = super::super::crypto::seal(&[3; 32], 1, &in_bytes);
    let mut name_event = vec![0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5];
    name_event.extend_from_slice(b"hello");
    let chat_bytes = photon_datagram(&name_event);
    let chat_packet = super::super::crypto::seal(&[3; 32], 4, &chat_bytes);
    let mut heading = event_12_at(None, 10, [0.0, 0.0, 0.0]);
    heading[9] += 1;
    heading.push(0); // east-facing 90-degree yaw
    let out_bytes = photon_datagram(&heading);
    let out_packet = super::super::crypto::seal(&[3; 32], 2, &out_bytes);

    engine.media.text_enabled = true;
    engine.batch.cached_outputs = (true, true, false);
    engine.batch.batching = true;
    engine.note_captured_packet(true);
    engine.receive_packet(
        inbound_conn.clone(),
        true,
        &in_packet,
        &in_bytes,
        now,
        true,
        true,
    );
    engine.note_captured_packet(true);
    engine.receive_packet(
        inbound_conn,
        true,
        &chat_packet,
        &chat_bytes,
        now,
        true,
        true,
    );
    engine.note_captured_packet(false);
    engine.receive_packet(
        rewritten_outbound_conn,
        false,
        &out_packet,
        &out_bytes,
        now,
        true,
        true,
    );
    engine.end_batch(now);
    engine.tick(now + Duration::from_millis(250));

    assert_eq!(engine.protocol.flows.len(), 1);
    let guard = status.lock().unwrap();
    assert!(guard.proximity.local_position);
    assert!(guard.proximity.local_view);
    assert_eq!(guard.proximity.tracked_players, 1);
    assert_eq!(guard.proximity.in_view_players, 1);
    let distance = guard
        .players
        .iter()
        .find_map(|player| player.distance_m)
        .expect("remote player distance_m populated via challenge-matched outbound flow");
    assert!(
        (distance - 6.0).abs() < 0.05,
        "expected ~6.0m, got {distance}"
    );
}

#[test]
fn enhanced_capture_mode_rejects_ambiguous_duplicate_challenge_outbound_fallback() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    )
    .with_enhanced_capture_mode(true);
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });

    let inbound_a = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };
    let inbound_b = Connection {
        local: "192.168.1.5:53001".parse().unwrap(),
        remote: "34.120.1.3:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };
    let rewritten_outbound = Connection {
        local: "192.168.1.5:61234".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };

    let now = Instant::now();
    let in_bytes_a = photon_datagram(&event_12_at(Some(7), 10, [6.0, 0.0, 0.0]));
    let in_packet_a = super::super::crypto::seal(&[3; 32], 1, &in_bytes_a);
    let in_bytes_b = photon_datagram(&event_12_at(Some(8), 10, [4.0, 0.0, 0.0]));
    let in_packet_b = super::super::crypto::seal(&[3; 32], 2, &in_bytes_b);
    let mut heading = event_12_at(None, 10, [0.0, 0.0, 0.0]);
    heading[9] += 1;
    heading.push(0);
    let out_bytes = photon_datagram(&heading);
    let out_packet = super::super::crypto::seal(&[3; 32], 3, &out_bytes);

    engine.batch.cached_outputs = (true, false, false);
    engine.batch.batching = true;
    engine.receive_packet(inbound_a, true, &in_packet_a, &in_bytes_a, now, true, false);
    engine.receive_packet(inbound_b, true, &in_packet_b, &in_bytes_b, now, true, false);
    engine.receive_packet(
        rewritten_outbound,
        false,
        &out_packet,
        &out_bytes,
        now,
        true,
        false,
    );
    engine.end_batch(now);
    engine.tick(now + Duration::from_millis(250));

    assert_eq!(engine.protocol.flows.len(), 2);
    let guard = status.lock().unwrap();
    assert!(!guard.proximity.local_position);
    assert!(!guard.proximity.local_view);
    assert!(
        guard
            .players
            .iter()
            .all(|player| player.distance_m.is_none())
    );
}

#[test]
fn enhanced_capture_mode_outbound_before_inbound_still_correlates_to_inbound_flow() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    )
    .with_enhanced_capture_mode(true);
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });

    let inbound_conn = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };
    let rewritten_outbound_conn = Connection {
        local: "192.168.1.5:61234".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };

    let now = Instant::now();
    // First outbound packet arrives BEFORE any inbound packet on the session.
    let mut heading1 = event_12_at(None, 9, [0.0, 0.0, 0.0]);
    heading1[9] += 1;
    heading1.push(0);
    let out1_bytes = photon_datagram(&heading1);
    let out1_packet = super::super::crypto::seal(&[3; 32], 1, &out1_bytes);

    let in_bytes = photon_datagram(&event_12_at(Some(7), 10, [6.0, 0.0, 0.0]));
    let in_packet = super::super::crypto::seal(&[3; 32], 2, &in_bytes);
    let mut name_event = vec![0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5];
    name_event.extend_from_slice(b"hello");
    let chat_bytes = photon_datagram(&name_event);
    let chat_packet = super::super::crypto::seal(&[3; 32], 3, &chat_bytes);

    let mut heading2 = event_12_at(None, 11, [0.0, 0.0, 0.0]);
    heading2[9] += 1;
    heading2.push(0);
    let out2_bytes = photon_datagram(&heading2);
    let out2_packet = super::super::crypto::seal(&[3; 32], 4, &out2_bytes);

    engine.media.text_enabled = true;
    engine.batch.cached_outputs = (true, true, false);
    engine.batch.batching = true;
    engine.receive_packet(
        rewritten_outbound_conn.clone(),
        false,
        &out1_packet,
        &out1_bytes,
        now,
        true,
        true,
    );
    engine.receive_packet(
        inbound_conn.clone(),
        true,
        &in_packet,
        &in_bytes,
        now,
        true,
        true,
    );
    engine.receive_packet(
        inbound_conn,
        true,
        &chat_packet,
        &chat_bytes,
        now,
        true,
        true,
    );
    engine.receive_packet(
        rewritten_outbound_conn,
        false,
        &out2_packet,
        &out2_bytes,
        now,
        true,
        true,
    );
    engine.end_batch(now);
    engine.tick(now + Duration::from_millis(250));

    // The orphaned outbound-only flow must be cleaned up and re-bound to the inbound flow.
    assert_eq!(engine.protocol.flows.len(), 1);
    let guard = status.lock().unwrap();
    assert!(guard.proximity.local_position);
    assert!(guard.proximity.local_view);
    let distance = guard
        .players
        .iter()
        .find_map(|player| player.distance_m)
        .expect("distance_m must recover once inbound flow arrives");
    assert!(
        (distance - 6.0).abs() < 0.05,
        "expected ~6.0m, got {distance}"
    );
}

#[test]
fn enhanced_capture_mode_normal_direct_connection_and_room_restore_preserves_distances() {
    let owner = crate::vrchat_process::ProcessIdentity {
        pid: 4242,
        created: 99,
    };
    let room_token = 7u64;
    let cache = super::super::cache::SessionCache::default();
    let direct_conn = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };

    // Phase 1: normal direct connection with enhanced_capture_mode = false.
    let (voice_tx_1, _voice_rx_1) = tokio::sync::mpsc::channel(8);
    let outputs_1 = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx_1),
    ));
    let status_1 = Arc::default();
    let mut engine_1 = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs_1)),
        Arc::clone(&status_1),
    )
    .with_enhanced_capture_mode(false);
    engine_1.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine_1.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });

    let t0 = Instant::now();
    let in_bytes_1 = photon_datagram(&event_12_at(Some(7), 10, [5.0, 0.0, 0.0]));
    let in_packet_1 = super::super::crypto::seal(&[3; 32], 1, &in_bytes_1);
    let mut name_event = vec![0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5];
    name_event.extend_from_slice(b"hello");
    let chat_bytes = photon_datagram(&name_event);
    let chat_packet = super::super::crypto::seal(&[3; 32], 2, &chat_bytes);
    let mut heading_1 = event_12_at(None, 10, [0.0, 0.0, 0.0]);
    heading_1[9] += 1;
    heading_1.push(0);
    let out_bytes_1 = photon_datagram(&heading_1);
    let out_packet_1 = super::super::crypto::seal(&[3; 32], 3, &out_bytes_1);

    engine_1.media.text_enabled = true;
    engine_1.batch.cached_outputs = (true, true, false);
    engine_1.batch.batching = true;
    engine_1.receive_packet(
        direct_conn.clone(),
        true,
        &in_packet_1,
        &in_bytes_1,
        t0,
        true,
        true,
    );
    engine_1.receive_packet(
        direct_conn.clone(),
        true,
        &chat_packet,
        &chat_bytes,
        t0,
        true,
        true,
    );
    engine_1.receive_packet(
        direct_conn.clone(),
        false,
        &out_packet_1,
        &out_bytes_1,
        t0,
        true,
        true,
    );
    engine_1.end_batch(t0);
    engine_1.tick(t0 + Duration::from_millis(250));
    {
        let guard = status_1.lock().unwrap();
        assert!(guard.proximity.local_position);
        assert!(guard.proximity.local_view);
        let d = guard
            .players
            .iter()
            .find_map(|p| p.distance_m)
            .expect("distance_m before toggle");
        assert!((d - 5.0).abs() < 0.05);
    }

    // Simulate toggling enhanced_capture_mode ON via network_restart (take_metadata -> restore_room).
    *cache.room.lock().unwrap() = Some(engine_1.take_metadata(owner, room_token));

    // Phase 2: new Engine with enhanced_capture_mode = true on the same direct connection.
    let (voice_tx_2, _voice_rx_2) = tokio::sync::mpsc::channel(8);
    let outputs_2 = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx_2),
    ));
    let status_2 = Arc::default();
    let mut engine_2 = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs_2)),
        Arc::clone(&status_2),
    )
    .with_enhanced_capture_mode(true);
    engine_2.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine_2.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });
    engine_2.restore_room(&cache, owner, room_token);
    let (restored_challenges, restored_at) = engine_2.active_inbound_challenges();
    assert_eq!(restored_challenges, vec![[9, 8, 7, 6]]);
    assert!(restored_at.is_some());

    let t1 = t0 + Duration::from_millis(300);
    let in_bytes_2 = photon_datagram(&event_12_at(Some(7), 20, [4.0, 0.0, 0.0]));
    let in_packet_2 = super::super::crypto::seal(&[3; 32], 4, &in_bytes_2);
    let mut heading_2 = event_12_at(None, 20, [0.0, 0.0, 0.0]);
    heading_2[9] += 1;
    heading_2.push(0);
    let out_bytes_2 = photon_datagram(&heading_2);
    let out_packet_2 = super::super::crypto::seal(&[3; 32], 5, &out_bytes_2);

    engine_2.batch.cached_outputs = (true, true, false);
    engine_2.batch.batching = true;
    engine_2.receive_packet(
        direct_conn.clone(),
        false,
        &out_packet_2,
        &out_bytes_2,
        t1,
        true,
        true,
    );
    engine_2.receive_packet(direct_conn, true, &in_packet_2, &in_bytes_2, t1, true, true);
    engine_2.end_batch(t1);
    engine_2.tick(t1 + Duration::from_millis(250));

    assert_eq!(engine_2.protocol.flows.len(), 1);
    let guard = status_2.lock().unwrap();
    assert!(guard.proximity.local_position);
    assert!(guard.proximity.local_view);
    assert_eq!(guard.proximity.tracked_players, 1);
    assert_eq!(guard.proximity.in_view_players, 1);
    let distance = guard
        .players
        .iter()
        .find_map(|player| player.distance_m)
        .expect("distance_m preserved after toggling enhanced_capture_mode ON");
    assert!(
        (distance - 4.0).abs() < 0.05,
        "expected ~4.0m, got {distance}"
    );
}

#[test]
fn standby_mode_tracks_player_distances_even_when_proximity_filter_is_disabled() {
    let mut outputs_raw = super::super::session::Outputs::default();
    outputs_raw.standby_active = true;
    let outputs = Arc::new(std::sync::Mutex::new(outputs_raw));
    let status = Arc::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    )
    .with_enhanced_capture_mode(true);
    // Default proximity_config.enabled is false (radius filtering off).
    assert!(!engine.spatial.proximity_config.enabled);

    let inbound_conn = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };
    let rewritten_outbound_conn = Connection {
        local: "192.168.1.5:61234".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [9, 8, 7, 6],
    };

    let t0 = Instant::now();
    let name_bytes = photon_datagram(&super::super::names::tests::user_fixture(
        7,
        Some("Alice"),
        Some("usr_00000000-0000-4000-8000-000000000007"),
    ));
    let name_packet = super::super::crypto::seal(&[3; 32], 1, &name_bytes);
    let in_bytes = photon_datagram(&event_12_at(Some(7), 10, [6.0, 0.0, 0.0]));
    let in_packet = super::super::crypto::seal(&[3; 32], 2, &in_bytes);
    let out_bytes = photon_datagram(&event_12_at(None, 10, [0.0, 0.0, 0.0]));
    let out_packet = super::super::crypto::seal(&[3; 32], 3, &out_bytes);

    // Standby only: voice_enabled = false, chatbox_enabled = false, standby = true.
    engine.batch.cached_outputs = (false, false, true);
    engine.batch.batching = true;
    engine.note_captured_packet(true);
    engine.receive_packet(
        inbound_conn.clone(),
        true,
        &name_packet,
        &name_bytes,
        t0,
        false,
        false,
    );
    engine.note_captured_packet(true);
    engine.receive_packet(inbound_conn, true, &in_packet, &in_bytes, t0, false, false);
    engine.note_captured_packet(false);
    engine.receive_packet(
        rewritten_outbound_conn,
        false,
        &out_packet,
        &out_bytes,
        t0,
        false,
        false,
    );
    engine.end_batch(t0);
    // When spatial features (proximity filter / view priority) are off, tick refreshes every 1s.
    engine.tick(t0 + Duration::from_secs(1));

    {
        let guard = status.lock().unwrap();
        assert_eq!(guard.captured_outbound_packets, 1);
        assert_eq!(guard.decrypted_outbound_packets, 1);
        assert!(guard.proximity.local_position);
        assert_eq!(guard.proximity.tracked_players, 1);
        assert_eq!(guard.players.len(), 1);
        let distance = guard.players[0].distance_m.expect(
            "standby mode must display player distance_m even when proximity filter is off",
        );
        assert!(
            (distance - 6.0).abs() < 0.05,
            "expected ~6.0m, got {distance}"
        );
    }

    // Leaving world clears proximity and disables standby spatial decoding while world_ready = false.
    engine.set_world_ready(false, false);
    let t1 = t0 + Duration::from_secs(2);
    let out_bytes_2 = photon_datagram(&event_12_at(None, 11, [1.0, 0.0, 0.0]));
    let out_packet_2 = super::super::crypto::seal(&[3; 32], 4, &out_bytes_2);
    engine.receive_packet(
        Connection {
            local: "192.168.1.5:61234".parse().unwrap(),
            remote: "34.120.1.2:27002".parse().unwrap(),
            challenge: [9, 8, 7, 6],
        },
        false,
        &out_packet_2,
        &out_bytes_2,
        t1,
        false,
        false,
    );
    engine.tick(t1 + Duration::from_secs(1));
    assert!(!status.lock().unwrap().proximity.local_position);
}

#[test]
fn enhanced_capture_mode_rebinds_outbound_when_exact_flow_inbound_is_stale() {
    let (tx, _rx) = tokio::sync::mpsc::channel(32);
    let status = SharedStatus::default();
    let mut engine = Engine::new(None, 0, tx, Arc::clone(&status)).with_enhanced_capture_mode(true);
    let t0 = Instant::now();

    let old_conn = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [7, 7, 7, 7],
    };
    let new_inbound_conn = Connection {
        local: "192.168.1.5:53001".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [7, 7, 7, 7],
    };

    // Initial inbound on port 53000.
    let old_in_bytes = photon_datagram(&event_12_at(Some(2), 1, [1.0, 0.0, 0.0]));
    let old_in_pkt = super::super::crypto::seal(&[5; 32], 1, &old_in_bytes);
    engine.receive(old_conn.clone(), true, &old_in_pkt, &old_in_bytes, t0);

    // 31 seconds later, inbound has moved to port 53001 while port 53000 is stale.
    let t1 = t0 + Duration::from_secs(31);
    let name_bytes = photon_datagram(&super::super::names::tests::user_fixture(
        3,
        Some("Bob"),
        Some("usr_00000000-0000-4000-8000-000000000002"),
    ));
    let name_pkt = super::super::crypto::seal(&[5; 32], 2, &name_bytes);
    engine.receive(new_inbound_conn.clone(), true, &name_pkt, &name_bytes, t1);

    let new_in_bytes = photon_datagram(&event_12_at(Some(3), 10, [0.0, 0.0, 8.0]));
    let new_in_pkt = super::super::crypto::seal(&[5; 32], 3, &new_in_bytes);
    engine.receive(new_inbound_conn, true, &new_in_pkt, &new_in_bytes, t1);

    // Outbound still appears on the old port 53000 with the same challenge.
    let out_bytes = photon_datagram(&event_12_at(None, 10, [0.0, 0.0, 0.0]));
    let out_pkt = super::super::crypto::seal(&[5; 32], 4, &out_bytes);
    engine.receive(old_conn, false, &out_pkt, &out_bytes, t1);

    engine.tick(t1 + Duration::from_secs(1));
    let guard = status.lock().unwrap();
    let bob = guard
        .players
        .iter()
        .find(|p| p.speaker.display_name.as_deref() == Some("Bob"))
        .expect("Bob in roster");
    let distance = bob
        .distance_m
        .expect("outbound on stale exact flow must rebind to fresh active inbound flow");
    assert!(
        (distance - 8.0).abs() < 0.05,
        "expected ~8.0m, got {distance}"
    );
}

#[test]
fn enhanced_capture_mode_normal_direct_connection_from_scratch_tracks_distances_and_counters() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = SharedStatus::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    )
    .with_enhanced_capture_mode(true);
    engine.set_proximity(crate::config::PlayerProximityConfig {
        enabled: true,
        radius_m: 10.0,
    });
    engine.set_view_priority(PlayerViewPriorityConfig {
        enabled: true,
        horizontal_fov_deg: 60.0,
    });

    let direct_conn = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [4, 3, 2, 1],
    };
    let t0 = Instant::now();

    // Direct outbound arrives first before any inbound packet on the same (port, challenge).
    let mut heading = event_12_at(None, 10, [0.0, 0.0, 0.0]);
    heading[9] += 1;
    heading.push(0); // east-facing 90-degree yaw
    let out_bytes = photon_datagram(&heading);
    let out_packet = super::super::crypto::seal(&[3; 32], 1, &out_bytes);

    let name_bytes = photon_datagram(&super::super::names::tests::user_fixture(
        7,
        Some("Alice"),
        Some("usr_00000000-0000-4000-8000-000000000007"),
    ));
    let name_packet = super::super::crypto::seal(&[3; 32], 2, &name_bytes);
    let in_bytes = photon_datagram(&event_12_at(Some(7), 10, [3.0, 0.0, 0.0]));
    let in_packet = super::super::crypto::seal(&[3; 32], 3, &in_bytes);

    engine.batch.cached_outputs = (true, false, false);
    engine.batch.batching = true;
    engine.note_captured_packet(false);
    engine.receive_packet(
        direct_conn.clone(),
        false,
        &out_packet,
        &out_bytes,
        t0,
        true,
        false,
    );
    engine.note_captured_packet(true);
    engine.receive_packet(
        direct_conn.clone(),
        true,
        &name_packet,
        &name_bytes,
        t0,
        true,
        false,
    );
    engine.note_captured_packet(true);
    engine.receive_packet(direct_conn, true, &in_packet, &in_bytes, t0, true, false);
    engine.end_batch(t0);
    engine.tick(t0 + Duration::from_millis(250));

    assert_eq!(engine.protocol.flows.len(), 1);
    let guard = status.lock().unwrap();
    assert!(guard.proximity.local_position);
    assert!(guard.proximity.local_view);
    assert_eq!(guard.proximity.tracked_players, 1);
    assert_eq!(guard.proximity.in_view_players, 1);
    assert_eq!(guard.captured_packets, 3);
    assert_eq!(guard.captured_inbound_packets, 2);
    assert_eq!(guard.captured_outbound_packets, 1);
    assert_eq!(guard.decrypted_packets, 3);
    assert_eq!(guard.decrypted_inbound_packets, 2);
    assert_eq!(guard.decrypted_outbound_packets, 1);
    let distance = guard
        .players
        .iter()
        .find_map(|player| player.distance_m)
        .expect("distance_m on normal direct connection with enhanced_capture_mode = true");
    assert!(
        (distance - 3.0).abs() < 0.05,
        "expected ~3.0m, got {distance}"
    );
}

#[test]
fn world_switch_resets_directional_packet_counters_for_outbound_missing_diagnostics() {
    let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
    let outputs = Arc::new(std::sync::Mutex::new(
        super::super::session::Outputs::with_voice(voice_tx),
    ));
    let status = SharedStatus::default();
    let mut engine = Engine::new(
        None,
        0,
        EventSender(Arc::clone(&outputs)),
        Arc::clone(&status),
    )
    .with_enhanced_capture_mode(true);

    let world_a_conn = Connection {
        local: "192.168.1.5:53000".parse().unwrap(),
        remote: "34.120.1.2:27002".parse().unwrap(),
        challenge: [1, 1, 1, 1],
    };
    let world_b_conn = Connection {
        local: "192.168.1.5:53001".parse().unwrap(),
        remote: "34.120.1.3:27002".parse().unwrap(),
        challenge: [2, 2, 2, 2],
    };
    let world_c_conn = Connection {
        local: "192.168.1.5:53002".parse().unwrap(),
        remote: "34.120.1.4:27002".parse().unwrap(),
        challenge: [3, 3, 3, 3],
    };
    let t0 = Instant::now();

    // World A: direct inbound and outbound packets arrive normally.
    let in_a_bytes = photon_datagram(&event_12_at(Some(7), 10, [4.0, 0.0, 0.0]));
    let in_a_pkt = super::super::crypto::seal(&[3; 32], 1, &in_a_bytes);
    let out_a_bytes = photon_datagram(&event_12_at(None, 10, [0.0, 0.0, 0.0]));
    let out_a_pkt = super::super::crypto::seal(&[3; 32], 2, &out_a_bytes);
    engine.batch.cached_outputs = (true, false, false);
    engine.batch.batching = true;
    engine.note_captured_packet(true);
    engine.receive_packet(
        world_a_conn.clone(),
        true,
        &in_a_pkt,
        &in_a_bytes,
        t0,
        true,
        false,
    );
    engine.note_captured_packet(false);
    engine.receive_packet(
        world_a_conn,
        false,
        &out_a_pkt,
        &out_a_bytes,
        t0,
        true,
        false,
    );
    engine.end_batch(t0);
    engine.tick(t0 + Duration::from_secs(1));
    {
        let guard = status.lock().unwrap();
        assert_eq!(guard.captured_inbound_packets, 1);
        assert_eq!(guard.captured_outbound_packets, 1);
        assert_eq!(guard.decrypted_inbound_packets, 1);
        assert_eq!(guard.decrypted_outbound_packets, 1);
        assert!(guard.proximity.local_position);
    }

    // Switch to World B via log-driven world leave: counters must reset to 0.
    engine.set_world_ready(false, false);
    {
        let guard = status.lock().unwrap();
        assert_eq!(guard.captured_packets, 0);
        assert_eq!(guard.captured_inbound_packets, 0);
        assert_eq!(guard.captured_outbound_packets, 0);
        assert_eq!(guard.decrypted_packets, 0);
        assert_eq!(guard.decrypted_inbound_packets, 0);
        assert_eq!(guard.decrypted_outbound_packets, 0);
        assert!(!guard.proximity.local_position);
    }

    // World B (e.g. under UU process mode): only inbound packets arrive, 0 outbound.
    engine.set_world_ready(true, false);
    let t1 = t0 + Duration::from_secs(2);
    let in_b_bytes = photon_datagram(&event_12_at(Some(8), 20, [5.0, 0.0, 0.0]));
    let in_b_pkt = super::super::crypto::seal(&[3; 32], 3, &in_b_bytes);
    engine.batch.cached_outputs = (true, false, false);
    engine.batch.batching = true;
    engine.note_captured_packet(true);
    engine.receive_packet(world_b_conn, true, &in_b_pkt, &in_b_bytes, t1, true, false);
    engine.end_batch(t1);
    {
        let guard = status.lock().unwrap();
        assert_eq!(guard.captured_packets, 1);
        assert_eq!(guard.captured_inbound_packets, 1);
        assert_eq!(guard.captured_outbound_packets, 0);
        assert_eq!(guard.decrypted_packets, 1);
        assert_eq!(guard.decrypted_inbound_packets, 1);
        assert_eq!(guard.decrypted_outbound_packets, 0);
        assert!(!guard.proximity.local_position);
    }

    // Packet-driven room transition (World B -> World C via JoinGame) also resets previous counters.
    let t2 = t1 + Duration::from_secs(2);
    let join_c_bytes = photon_datagram(&joined_world_message(
        "wrld_00000000-0000-4000-8000-000000000003:instC",
    ));
    let join_c_pkt = super::super::crypto::seal(&[3; 32], 4, &join_c_bytes);
    engine.batch.cached_outputs = (true, false, false);
    engine.batch.batching = true;
    engine.note_captured_packet(false);
    engine.receive_packet(
        world_c_conn,
        false,
        &join_c_pkt,
        &join_c_bytes,
        t2,
        true,
        false,
    );
    engine.end_batch(t2);
    {
        let guard = status.lock().unwrap();
        assert_eq!(guard.captured_packets, 0);
        assert_eq!(guard.captured_inbound_packets, 0);
        assert_eq!(guard.captured_outbound_packets, 0);
        assert_eq!(guard.decrypted_packets, 0);
        assert_eq!(guard.decrypted_inbound_packets, 0);
        assert_eq!(guard.decrypted_outbound_packets, 0);
    }
}
