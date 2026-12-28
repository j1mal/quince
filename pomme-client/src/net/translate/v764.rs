use super::*;

impl Ids764 {
    pub(super) fn rewrite(&self, id: u32) -> Option<FrameRewrite> {
        Some(match id {
            i if i == self.set_objective_id => translate_set_objective_764,
            i if i == self.resource_pack_push_id => translate_resource_pack_764,
            _ => return None,
        })
    }

    /// Rewrites the JSON components of a packet whose layout is otherwise
    /// unchanged, leaving the rest of the translation chain to run on the
    /// converted payload. Outer `None` = not a component packet;
    /// `Some(None)` = unparsable, drop the frame.
    #[allow(clippy::option_option)]
    pub(super) fn component_pass(&self, id: u32, payload: &[u8]) -> Option<Option<Vec<u8>>> {
        let mut cur = Cursor::new(payload);
        let mut out = Vec::with_capacity(payload.len() + 16);
        let walked = match id {
            i if i == self.system_chat_id
                || i == self.set_action_bar_id
                || i == self.set_title_id
                || i == self.set_subtitle_id
                || i == self.disconnect_id =>
            {
                transcode_component(&mut cur, &mut out)
            }
            i if i == self.tab_list_id => transcode_component(&mut cur, &mut out)
                .and_then(|()| transcode_component(&mut cur, &mut out)),
            i if i == self.open_screen_id => copy_then_transcode(&mut cur, &mut out, 2),
            i if i == self.combat_kill_id => copy_then_transcode(&mut cur, &mut out, 1),
            i if i == self.boss_event_id => transcode_boss_event(&mut cur, &mut out),
            i if i == self.set_player_team_id => transcode_team(&mut cur, &mut out),
            i if i == self.player_chat_id => transcode_player_chat(&mut cur, &mut out),
            i if i == self.disguised_chat_id => transcode_component(&mut cur, &mut out)
                .and_then(|()| transcode_chat_type(&mut cur, &mut out)),
            i if i == self.player_info_id => transcode_player_info(&mut cur, &mut out),
            i if i == self.map_item_data_id => transcode_map(&mut cur, &mut out),
            i if i == self.command_suggestions_id => transcode_suggestions(&mut cur, &mut out),
            _ => return None,
        };
        Some(walked.map(|()| {
            out.extend_from_slice(&payload[cur.position() as usize..]);
            out
        }))
    }
}

/// Rewrites the 1.20.2 `set_score`: the method byte is gone (a REMOVE
/// becomes the `reset_score` packet 1.20.3 added) and the trailing nullable
/// display/numberFormat pair 1.20.3 added is synthesized absent.
pub(super) fn translate_set_score_764(v: &Ids764, payload: &[u8]) -> Option<Vec<u8>> {
    let mut cur = Cursor::new(payload);
    let mut owner = Vec::new();
    copy_utf(&mut cur, &mut owner)?;
    let method = var_u32(&mut cur)?;
    let mut objective = Vec::new();
    copy_utf(&mut cur, &mut objective)?;

    let mut out = Vec::with_capacity(payload.len() + 4);
    if method == 1 {
        // An empty objective resets the owner's scores in every objective.
        wire::write_varint(&mut out, v.reset_score_id);
        out.extend_from_slice(&owner);
        if objective == [0] {
            out.push(0);
        } else {
            out.push(1);
            out.extend_from_slice(&objective);
        }
        return Some(out);
    }
    wire::write_varint(&mut out, v.set_score_id);
    out.extend_from_slice(&owner);
    out.extend_from_slice(&objective);
    copy_varint(&mut cur, &mut out)?; // score
    out.extend_from_slice(&[0, 0]); // no display, no number format
    Some(out)
}

/// Rewrites the 1.20.2 `set_objective`, which ends at the render type; the
/// nullable numberFormat 1.20.3 appended is synthesized absent and the
/// display name transcodes.
pub(super) fn translate_set_objective_764(id: u32, payload: &[u8]) -> Option<Vec<u8>> {
    let mut cur = Cursor::new(payload);
    let mut out = Vec::with_capacity(payload.len() + 8);
    wire::write_varint(&mut out, id);
    copy_utf(&mut cur, &mut out)?; // objective name
    let method = read_u8(&mut cur)?;
    out.push(method);
    if matches!(method, 0 | 2) {
        transcode_component(&mut cur, &mut out)?;
        copy_varint(&mut cur, &mut out)?; // render type
        // 26.2 wraps the number format in an optional; zero is absent.
        out.push(0);
    }
    Some(out)
}

/// Rewrites the unsplit 1.20.2 `resource_pack` into `resource_pack_push`:
/// a zero pack UUID is synthesized (the serverbound reply strips it) and
/// the nullable prompt transcodes. Shared by the game and config phases.
pub(super) fn translate_resource_pack_764(id: u32, payload: &[u8]) -> Option<Vec<u8>> {
    let mut cur = Cursor::new(payload);
    let mut out = Vec::with_capacity(payload.len() + 18);
    wire::write_varint(&mut out, id);
    out.extend_from_slice(&[0; 16]); // synthesized pack uuid
    copy_utf(&mut cur, &mut out)?; // url
    copy_utf(&mut cur, &mut out)?; // hash
    copy_bytes(&mut cur, &mut out, 1)?; // required
    copy_optional(&mut cur, &mut out, transcode_component)?; // prompt
    Some(out)
}

/// Rewrites the serverbound `resource_pack` reply for 1.20.2: the pack
/// UUID 1.20.3 prepended is stripped and the post-1.20.2 action values
/// clamp to the original four (downloaded -> accepted, failures -> failed
/// download, discarded -> declined).
pub(super) fn translate_resource_pack_response_764(old_id: u32, payload: &[u8]) -> Vec<Vec<u8>> {
    let rewrite = || {
        let mut cur = Cursor::new(payload);
        advance(&mut cur, 16)?; // pack uuid
        let action = var_u32(&mut cur)?;
        let action = match action {
            0..=3 => action,
            4 => 3,
            5 | 6 => 2,
            _ => 1,
        };
        let mut out = Vec::with_capacity(4);
        wire::write_varint(&mut out, old_id);
        wire::write_varint(&mut out, action);
        Some(out)
    };
    match rewrite() {
        Some(out) => vec![out],
        None => Vec::new(),
    }
}

/// Rewrites `explode` as sent before 1.20.3: the center, the power, the
/// blocks it broke as three offset bytes each, and the player's knockback as
/// floats. The particle and the sound were the client's own choice
/// (`ClientLevel.handleExplosion`, `Explosion.finalizeExplosion`). The broken
/// blocks arrive as block updates too.
pub(super) fn translate_explode_764(id: u32, payload: &[u8]) -> Option<Vec<u8>> {
    let mut cur = Cursor::new(payload);
    advance(&mut cur, 24)?; // center doubles
    let power = read_f32(&mut cur)?;
    let blocks = var_u32(&mut cur)?;
    advance(&mut cur, (blocks as usize).checked_mul(3)?)?;
    let knockback = [
        read_f32(&mut cur)?,
        read_f32(&mut cur)?,
        read_f32(&mut cur)?,
    ];

    let native = RegistryTable::native();
    let particle = if power < 2.0 {
        "explosion"
    } else {
        "explosion_emitter"
    };
    let particle = native.id_of(ClientRegistry::ParticleType, particle)?;
    let sound = native.id_of(ClientRegistry::SoundEvent, "entity.generic.explode")?;

    let mut out = Vec::with_capacity(72);
    wire::write_varint(&mut out, id);
    out.extend_from_slice(&payload[..28]); // center, radius
    out.extend_from_slice(&0i32.to_be_bytes()); // block count
    out.push(1);
    for axis in knockback {
        out.extend_from_slice(&f64::from(axis).to_be_bytes());
    }
    wire::write_varint(&mut out, particle);
    wire::write_varint(&mut out, sound + 1);
    out.push(0); // no block particles
    Some(out)
}

fn read_f32(cur: &mut Cursor<&[u8]>) -> Option<f32> {
    let at = cur.position() as usize;
    advance(cur, 4)?;
    let bytes = cur.get_ref().get(at..at + 4)?;
    Some(f32::from_be_bytes(bytes.try_into().ok()?))
}
