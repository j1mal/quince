use super::*;

/// Rewrites `set_entity_data` (`entityId`, then `(u8 index, varint
/// serializer, value)` entries terminated by `0xFF`) by remapping each
/// entry's serializer id through the wire version's `serializer_map`. Value
/// layouts are identical between the versions (verified serializer by
/// serializer); they're skipped, not decoded, except particle values, whose
/// type ids are remapped in place ([`translate_particles`]). An entry using
/// a serializer the native version dropped (1.21.8's `compound_tag`) is
/// stripped rather than failing the packet. An item-stack value can't
/// always be walked without full component codecs — the remainder is copied
/// verbatim, which is correct unless a shifted serializer or a lifted index
/// follows one. `lift` is how the entity's wire numbers its values other than
/// 26.3 (`SessionState::index_lifts`), once what mods `added` is out;
/// `minecart`
/// the display of a minecart synced in the layout before 1.21.5
/// ([`translate_legacy_minecart`]); `placeholder` what is
/// known of one whose type is a mod's.
/// TODO: an item frame's rotation after an unwalkable stack (1.20.4 and
/// older) keeps its wire index, where it reads as the frame's item and is
/// ignored; the item itself still lands.
/// TODO: translate shoulder-parrot NBT to 26.2's OptionalInt variant
/// instead of stripping it, so shoulder parrots show on old servers.
/// TODO: rewrite `painting_variant` values before 1.21.2: a plain registry
/// id through 1.20.6 (an unsynced registry before 1.21), an inline variant
/// without title and author on 1.21/1.21.1. Read as 26.2's holder, a
/// painting misreads its packet or draws nothing.
#[allow(clippy::too_many_arguments)]
pub(super) fn translate_entity_data(
    id: u32,
    payload: &[u8],
    ids: &GameIds,
    remaps: &RegistryRemaps,
    lift: Option<IndexShift>,
    added: modded::AddedData,
    mut minecart: Option<&mut LegacyMinecartDisplay>,
    mut placeholder: Option<&mut modded::Placeholder>,
    mod_tags: &mut Vec<(i32, simdnbt::owned::NbtCompound)>,
) -> Option<Vec<u8>> {
    let mut cur = Cursor::new(payload);
    let entity = var_u32(&mut cur)?;

    let mut out = Vec::with_capacity(payload.len() + 1);
    wire::write_varint(&mut out, id);
    out.extend_from_slice(&payload[..cur.position() as usize]);
    let mut unwanted = None;
    loop {
        if let Some((entry, index, value)) = unwanted.take() {
            out.truncate(entry);
            if let Some(placeholder) = placeholder.as_deref_mut() {
                placeholder.set(index, &payload[value..cur.position() as usize]);
            }
        }
        let entry = out.len();
        let index = read_u8(&mut cur)?;
        if index == 0xFF {
            if let Some(placeholder) = placeholder {
                placeholder.write_look(&mut out);
            }
            out.push(index);
            break;
        }
        let old = var_u32(&mut cur)?;
        let value_at = cur.position() as usize;
        let own = added.vanilla(index);
        if own.is_none() || placeholder.is_some() && modded::is_mod_entity_data(index) {
            unwanted = Some((entry, index, value_at));
        }
        let index = own.unwrap_or(index);
        let Some(new) = ids.serializer_map.to_native(old) else {
            if ids
                .serializer_map
                .names()
                .get(old as usize)
                .is_some_and(|name| name == "compound_tag")
            {
                // compound_tag values are network NBT; drop the entry.
                skip_nbt_root(&mut cur, ids.v763.is_some())?;
                if own.is_none() && ids.v763.is_some() {
                    let mut tag = Cursor::new(&payload[value_at..cur.position() as usize]);
                    if let Ok(simdnbt::owned::Nbt::Some(tag)) = simdnbt::owned::read(&mut tag) {
                        mod_tags.push((entity as i32, tag.as_compound()));
                    }
                }
                continue;
            }
            if ids
                .serializer_map
                .names()
                .get(old as usize)
                .is_some_and(|name| name == "dye_color")
            {
                // Only the cushion sends one, and its add_entity is dropped.
                varint_span(&mut cur)?;
                continue;
            }
            // A mod's own serializer, of which only recorded values are known.
            if let Some(length) = placeholder
                .as_deref()
                .and_then(|placeholder| placeholder.known_value(index, &payload[value_at..]))
            {
                advance(&mut cur, length)?;
                continue;
            }
            return modded::end_entity_data(out, entry, placeholder);
        };
        if let Some(cart) = minecart.as_deref_mut()
            && translate_legacy_minecart(index, new, &mut cur, cart, &mut out)?
        {
            continue;
        }
        out.push(lift.map_or(index, |lift| lift.native(index)));
        wire::write_varint(&mut out, new);
        if ids.v764.is_some() && matches!(new, 5 | 6) {
            // 764 component values are JSON strings; a skip would desync
            // the rest of the list, so a bad one drops the packet.
            let done = if new == 6 {
                copy_optional(&mut cur, &mut out, transcode_component)
            } else {
                transcode_component(&mut cur, &mut out)
            };
            done?;
            continue;
        }
        if new == 7 {
            if let Some(items) = &ids.items {
                items.items(remaps).stack(&mut cur, &mut out)?;
                continue;
            }
            // Without a grammar the version predates components (1.20.4).
            if translate_item_765(&mut cur, &mut out, ids.v763.is_some()).is_some() {
                continue;
            }
            tracing::debug!("Copying entity data tail verbatim past an item stack");
            out.extend_from_slice(&payload[value_at..]);
            return Some(out);
        }
        if new == 16 || new == 17 {
            let mut particles = Vec::new();
            if translate_particles(&mut cur, &mut particles, ids, remaps, new == 17).is_none() {
                return modded::end_entity_data(out, entry, placeholder);
            }
            out.extend_from_slice(&particles);
            continue;
        }
        if !skip_metadata_value(&mut cur, new)? {
            tracing::debug!("Copying entity data tail verbatim past serializer {old}");
            out.extend_from_slice(&payload[value_at..]);
            return Some(out);
        }
        out.extend_from_slice(&payload[value_at..cur.position() as usize]);
        if index == modded::POSE_INDEX
            && let Some(placeholder) = placeholder.as_deref_mut()
        {
            placeholder.set(index, &payload[value_at..cur.position() as usize]);
        }
    }
    out.extend_from_slice(&payload[cur.position() as usize..]);
    Some(out)
}

/// A pre-1.21.5 minecart's display entry in 1.21.5's layout: the block's
/// state id at 11 and its flag at 13 become the optional state at 11, shown
/// only with the flag set, and the furnace's fuel moves from 14 to 13.
/// `Some(false)` leaves the entry to the caller.
fn translate_legacy_minecart(
    index: u8,
    serializer: u32,
    cur: &mut Cursor<&[u8]>,
    cart: &mut LegacyMinecartDisplay,
    out: &mut Vec<u8>,
) -> Option<bool> {
    let native =
        pomme_protocol::entity_serializers::SerializerTable::for_protocol(NATIVE.protocol)?;
    let id_of = |name: &str| native.names().iter().position(|n| n == name);
    let serializer = Some(serializer as usize);
    match index {
        11 if serializer == id_of("int") => cart.block = var_u32(cur)?,
        13 if serializer == id_of("boolean") => cart.custom = read_u8(cur)? != 0,
        14 if serializer == id_of("boolean") => {
            out.push(13);
            wire::write_varint(out, serializer? as u32);
            out.push(read_u8(cur)?);
            return Some(true);
        }
        _ => return Some(false),
    }
    out.push(11);
    wire::write_varint(out, id_of("optional_block_state")? as u32);
    wire::write_varint(out, cart.optional_state());
    Some(true)
}

/// Advances past one entity-data value of the given native-version
/// serializer (the caller remaps first). `Some(false)` means the value (and
/// thus anything after it) can't be walked; `None` means the data is
/// malformed.
pub(super) fn skip_metadata_value(cur: &mut Cursor<&[u8]>, serializer: u32) -> Option<bool> {
    let Some(serializer) = ItemCodec::native()
        .entity_data_serializers()
        .get(serializer as usize)
    else {
        return Some(false);
    };
    Reader::on_cursor(cur, |r| serializer.skip_native_value(r)).ok()
}

/// Rewrites one particle (or, with `list`, a counted particle list):
/// each type id is remapped into the native space, a color payload
/// (`entity_effect`/`tinted_leaves`, an ARGB int on wire versions that have
/// it) is copied through, and payload-less particles pass bare. `None` (a
/// particle 26.2 dropped, or a payload the walker can't rewrite) fails the
/// packet — a verbatim fallback would leave wire-space ids and, in entity
/// data, any following entries' shifted serializer ids in place.
/// TODO: rewrite the remaining `PAYLOAD_PARTICLES` payloads (block states,
/// dust colors, items) so entities and explosions using them translate.
pub(super) fn translate_particles(
    cur: &mut Cursor<&[u8]>,
    out: &mut Vec<u8>,
    ids: &GameIds,
    remaps: &RegistryRemaps,
    list: bool,
) -> Option<()> {
    let count = if list {
        let count = var_u32(cur)?;
        wire::write_varint(out, count);
        count
    } else {
        1
    };
    for _ in 0..count {
        let old = var_u32(cur)?;
        let new = remaps.remap(ClientRegistry::ParticleType, old)?;
        wire::write_varint(out, new);
        let name = RegistryTable::native().name_of(ClientRegistry::ParticleType, new)?;
        match name {
            n if modded::is_opaque_particle(n) => return None,
            "entity_effect" | "tinted_leaves" if ids.color_particles => {
                let color_at = cur.position() as usize;
                advance(cur, 4)?;
                out.extend_from_slice(&cur.get_ref()[color_at..cur.position() as usize]);
            }
            // Before 1.20.5.
            n if PAYLOAD_PARTICLES.contains(&n) && !ids.color_particles => {
                old_particle_options(cur, out, n)?;
            }
            n if PAYLOAD_PARTICLES.contains(&n) => {
                if !ids.sized_particle_payloads {
                    tracing::debug!("Dropping a packet with an untranslatable {n} particle");
                    return None;
                }
                copy_particle_payload(cur, out, n, ids, remaps)?;
            }
            _ => {}
        }
    }
    Some(())
}

/// The options of a particle from before 1.20.5 as the native version has them:
/// colours were three floats, and some had none yet. `None` for one that
/// carries an item or a way to go.
fn old_particle_options(cur: &mut Cursor<&[u8]>, out: &mut Vec<u8>, name: &str) -> Option<()> {
    const WHITE: [u8; 4] = [0xFF; 4];
    let float = |cur: &mut Cursor<&[u8]>| {
        let at = cur.position() as usize;
        advance(cur, 4)?;
        let bytes = cur.get_ref().get(at..at + 4)?;
        Some(f32::from_be_bytes(bytes.try_into().ok()?))
    };
    let color = |cur: &mut Cursor<&[u8]>| {
        let mut argb = WHITE;
        for part in &mut argb[1..] {
            *part = (float(cur)?.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        Some(argb)
    };
    match name {
        "block" | "block_marker" | "falling_dust" | "shriek" => {
            let at = varint_span(cur)?;
            out.extend_from_slice(&cur.get_ref()[at]);
        }
        "dust" => {
            out.extend_from_slice(&color(cur)?);
            out.extend_from_slice(&float(cur)?.to_be_bytes());
        }
        "dust_color_transition" => {
            let from = color(cur)?;
            let size = float(cur)?;
            out.extend_from_slice(&from);
            out.extend_from_slice(&color(cur)?);
            out.extend_from_slice(&size.to_be_bytes());
        }
        "sculk_charge" => out.extend_from_slice(&float(cur)?.to_be_bytes()),
        "entity_effect" | "flash" => out.extend_from_slice(&WHITE),
        "effect" | "instant_effect" => {
            out.extend_from_slice(&WHITE);
            out.extend_from_slice(&1.0f32.to_be_bytes());
        }
        "dragon_breath" => out.extend_from_slice(&1.0f32.to_be_bytes()),
        _ => return None,
    }
    Some(())
}

/// Copies one 26.2 particle payload through (`net/minecraft/core/particles`
/// option codecs, byte-identical to 26.3's): block states stay in wire space
/// like every block id pomme reads, and an `item` goes through the wire
/// version's item grammar. `None` for a payload that can't be sized.
pub(super) fn copy_particle_payload(
    cur: &mut Cursor<&[u8]>,
    out: &mut Vec<u8>,
    name: &str,
    ids: &GameIds,
    remaps: &RegistryRemaps,
) -> Option<()> {
    let at = cur.position() as usize;
    match name {
        "block" | "block_crumble" | "block_marker" | "dust_pillar" | "falling_dust" | "shriek" => {
            varint_span(cur)?;
        }
        "dragon_breath" | "sculk_charge" | "entity_effect" | "tinted_leaves" | "flash"
        | "geyser" | "geyser_plume" => advance(cur, 4)?,
        "dust" | "effect" | "instant_effect" | "geyser_base" | "geyser_poof" => advance(cur, 8)?,
        "dust_color_transition" => advance(cur, 12)?,
        "trail" => {
            advance(cur, 28)?; // target, color
            varint_span(cur)?; // duration
        }
        "vibration" => {
            match var_u32(cur)? {
                0 => advance(cur, 8)?, // block position
                1 => {
                    varint_span(cur)?; // entity id
                    advance(cur, 4)?; // y offset
                }
                _ => return None,
            }
            varint_span(cur)?; // arrival ticks
        }
        "item" => {
            let item = var_u32(cur)?;
            wire::write_varint(out, remaps.remap(ClientRegistry::Item, item)?);
            let count = varint_span(cur)?;
            out.extend_from_slice(&cur.get_ref()[count]);
            return ids.items.as_ref()?.items(remaps).patch(cur, out);
        }
        _ => return None,
    }
    out.extend_from_slice(&cur.get_ref()[at..cur.position() as usize]);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(name: &str, old: &[u8]) -> Option<(Vec<u8>, usize)> {
        let mut out = Vec::new();
        let mut cur = Cursor::new(old);
        old_particle_options(&mut cur, &mut out, name)?;
        Some((out, cur.position() as usize))
    }

    #[test]
    fn old_particles_get_the_options_of_today() {
        let floats =
            |all: &[f32]| -> Vec<u8> { all.iter().flat_map(|f| f.to_be_bytes()).collect() };
        let mut dust = vec![0xFF, 0xFF, 0x80, 0x00];
        dust.extend(floats(&[2.0]));
        // One too bright is as bright as can be.
        assert_eq!(
            options("dust", &floats(&[9.0, 0.5, -1.0, 2.0])),
            Some((dust, 16))
        );
        assert_eq!(
            options("block", &[0x80, 0x01, 7]),
            Some((vec![0x80, 0x01], 2))
        );
        assert_eq!(options("effect", &[]).map(|(out, _)| out.len()), Some(8));
        assert_eq!(options("dust", &[0; 15]), None);
        assert_eq!(options("item", &[0; 15]), None);
    }
}
