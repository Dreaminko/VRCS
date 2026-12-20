use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use super::super::protocol::{self, Parser, VoicePacket};
use super::engine::{Flow, Participant, get_or_insert_participant, photon_header};

pub(super) struct DecodedOutbound {
    pub(super) joined_room: Option<String>,
    pub(super) changed: bool,
    pub(super) local_position: Option<super::super::proximity::Position>,
    pub(super) local_yaw: Option<(u32, f32)>,
}

pub(super) fn decode_outbound_messages(
    flow: &mut Flow,
    plaintext: &[u8],
    now: Instant,
    spatial_enabled: bool,
    is_departed: bool,
    voice_spatial: bool,
    view_priority_enabled: bool,
) -> DecodedOutbound {
    let mut joined_room = None;
    let mut changed = false;
    let mut local_position: Option<super::super::proximity::Position> = None;
    let mut local_yaw: Option<(u32, f32)> = None;
    let Flow {
        outbound,
        world: flow_world,
        epoch,
        inbound,
        participants,
        ..
    } = flow;
    outbound.for_each_message(plaintext, now, |message| match photon_header(message) {
        Some((2, 226)) => {
            if let Some(world) = protocol::joined_world(message) {
                joined_room = Some(world.clone());
                if flow_world.as_ref() != Some(&world) {
                    *flow_world = Some(world);
                    *epoch += 1;
                    *inbound = Parser::default();
                    participants.clear();
                    changed = true;
                }
            }
        }
        Some((2, 0xfd)) if spatial_enabled && !is_departed => {
            if let Some(decoded) = super::super::proximity::decode_message(message)
                && let super::super::proximity::PositionDecode::Sample(position) = decoded.position
            {
                if local_position.is_none_or(|previous| {
                    super::super::proximity::newer_tick(position.tick, previous.tick)
                }) {
                    local_position = Some(position);
                }
                if voice_spatial
                    && view_priority_enabled
                    && let Some(yaw) = decoded.yaw_deg
                    && local_yaw.is_none_or(|(tick, _)| {
                        super::super::proximity::newer_tick(position.tick, tick)
                    })
                {
                    local_yaw = Some((position.tick, yaw));
                }
            }
        }
        _ => {}
    });
    DecodedOutbound {
        joined_room,
        changed,
        local_position,
        local_yaw,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn decode_inbound_messages(
    flow: &mut Flow,
    session: &str,
    plaintext: &[u8],
    now: Instant,
    spatial_enabled: bool,
    text_enabled: bool,
    allow_text: bool,
    allow_voice: bool,
    opus_loaded: bool,
    player_positions: &mut Vec<(Arc<str>, super::super::proximity::Position)>,
    updates: &mut Vec<Participant>,
    departures: &mut Vec<Arc<str>>,
    texts: &mut Vec<(String, Participant)>,
    voices: &mut Vec<(VoicePacket, Arc<str>)>,
) {
    let flow_number = flow.number;
    let Flow {
        inbound,
        epoch,
        participants,
        next_participant,
        ..
    } = flow;
    let epoch_val = *epoch;
    inbound.for_each_message(plaintext, now, |message| match photon_header(message) {
        Some((4, 12)) if spatial_enabled => {
            if let Some(super::super::proximity::DecodedMessage {
                actor: Some(actor),
                position: super::super::proximity::PositionDecode::Sample(position),
                ..
            }) = super::super::proximity::decode_message(message)
                && let Some(participant) = get_or_insert_participant(
                    participants,
                    next_participant,
                    actor,
                    session,
                    flow_number,
                    epoch_val,
                )
            {
                player_positions.push((Arc::clone(&participant.speaker_id), position));
            }
        }
        Some((4, 42 | 253..=255)) => {
            apply_name_updates(
                message,
                participants,
                next_participant,
                session,
                flow_number,
                epoch_val,
                updates,
                departures,
            );
        }
        Some((4, 43)) if text_enabled && allow_text => {
            if let Some((actor, text)) = super::super::chatbox::parse(message)
                && let Some(participant) = get_or_insert_participant(
                    participants,
                    next_participant,
                    actor,
                    session,
                    flow_number,
                    epoch_val,
                )
            {
                texts.push((text, participant.clone()));
            }
        }
        Some((4, 1)) if allow_voice && opus_loaded => {
            if let Some(packets) = protocol::voice(message) {
                for packet in packets {
                    if let Some(participant) = get_or_insert_participant(
                        participants,
                        next_participant,
                        packet.actor,
                        session,
                        flow_number,
                        epoch_val,
                    ) {
                        voices.push((packet, Arc::clone(&participant.speaker_id)));
                    }
                }
            }
        }
        _ => {}
    });
}

#[allow(clippy::too_many_arguments)]
fn apply_name_updates(
    message: &[u8],
    participants: &mut HashMap<u16, Participant>,
    next_participant: &mut u64,
    session: &str,
    flow_number: u64,
    epoch_val: u64,
    updates: &mut Vec<Participant>,
    departures: &mut Vec<Arc<str>>,
) {
    for update in super::super::names::updates(message) {
        match update {
            super::super::names::Update::Name {
                actor,
                display_name,
                user_id,
            } => {
                if participants.get(&actor).is_some_and(|participant| {
                    participant.user_id.is_some()
                        && user_id.is_some()
                        && participant.user_id != user_id
                }) && let Some(previous) = participants.remove(&actor)
                {
                    departures.push(previous.speaker_id);
                }
                if let Some(ref uid) = user_id {
                    let stale_actors: Vec<_> = participants
                        .iter()
                        .filter(|(other_actor, participant)| {
                            **other_actor != actor
                                && participant.user_id.as_deref() == Some(uid.as_str())
                        })
                        .map(|(other_actor, _)| *other_actor)
                        .collect();
                    for stale_actor in stale_actors {
                        if let Some(previous) = participants.remove(&stale_actor) {
                            departures.push(previous.speaker_id);
                        }
                    }
                }
                if let Some(participant) = get_or_insert_participant(
                    participants,
                    next_participant,
                    actor,
                    session,
                    flow_number,
                    epoch_val,
                ) && ((display_name.is_some() && participant.display_name != display_name)
                    || (user_id.is_some() && participant.user_id != user_id))
                {
                    if display_name.is_some() {
                        participant.display_name = display_name;
                    }
                    if user_id.is_some() {
                        participant.user_id = user_id;
                    }
                    updates.push(participant.clone());
                }
            }
            super::super::names::Update::Left(actor) => {
                if let Some(participant) = participants.remove(&actor) {
                    departures.push(participant.speaker_id);
                }
            }
        }
    }
}
