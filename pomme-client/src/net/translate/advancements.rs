use super::*;

/// How a wire version's `update_advancements` differs from 26.2's, the
/// layout every version this rewrites shares its screen positions with.
#[derive(Clone, Copy)]
pub(super) struct AdvancementLayout {
    /// Through 1.21.11 a display's icon is a non-empty `ItemStack` (count,
    /// item, patch) rather than 26.1's `ItemStackTemplate`.
    pub icon_count_first: bool,
    /// Through 1.21.4 the packet lacks the trailing `showAdvancements`
    /// bool, true in every vanilla send path.
    pub append_show: bool,
}

/// `update_advancements` of 1.20.4 and before in the layout of 1.20.5: icons
/// as stacks of components, and with `json_text` (through 1.20.2) their words
/// as NBT; 1.20.1, whose NBT roots are named, also lists the criteria before
/// the requirements. A display with an empty icon goes: no later version can
/// send one.
pub(super) fn lift_update_advancements_765(
    payload: &[u8],
    json_text: bool,
    is_1_20_1: bool,
) -> Option<Vec<u8>> {
    let mut cur = Cursor::new(payload);
    let mut out = Vec::with_capacity(payload.len());
    copy_bytes(&mut cur, &mut out, 1)?; // reset
    for _ in 0..copy_varint(&mut cur, &mut out)? {
        copy_utf(&mut cur, &mut out)?; // id
        copy_optional(&mut cur, &mut out, copy_utf)?; // parent
        if read_u8(&mut cur)? != 0 {
            let mut display = Vec::new();
            for _ in 0..2 {
                // title, description
                if json_text {
                    transcode_component(&mut cur, &mut display)?;
                } else {
                    copy_nbt(&mut cur, &mut display)?;
                }
            }
            let icon_at = display.len();
            translate_item_765(&mut cur, &mut display, is_1_20_1)?;
            let shown = display[icon_at..] != [0];
            copy_varint(&mut cur, &mut display)?; // type
            let flags = read_i32(&mut cur)?;
            display.extend_from_slice(&flags.to_be_bytes());
            if flags & 1 != 0 {
                copy_utf(&mut cur, &mut display)?; // background
            }
            copy_bytes(&mut cur, &mut display, 8)?; // x, y
            out.push(u8::from(shown));
            if shown {
                out.append(&mut display);
            }
        } else {
            out.push(0);
        }
        if is_1_20_1 {
            for _ in 0..var_u32(&mut cur)? {
                skip_utf(&mut cur)?; // criterion
            }
        }
        for _ in 0..copy_varint(&mut cur, &mut out)? {
            for _ in 0..copy_varint(&mut cur, &mut out)? {
                copy_utf(&mut cur, &mut out)?; // requirement
            }
        }
        copy_bytes(&mut cur, &mut out, 1)?; // sends telemetry
    }
    out.extend_from_slice(&payload[cur.position() as usize..]);
    Some(out)
}

/// Rewrites `update_advancements` into the native layout: each display's
/// icon becomes an `ItemStackTemplate` (item, count, patch) in native ids,
/// its screen position (two floats) moves out of `DisplayInfo` to after the
/// entry, where 26.3 sends one even without a display, and the rest follows
/// `layout`. An icon whose item the native version lacks takes its display
/// with it, so that advancement is tracked but not shown. Without `items` the
/// icons' components are native already.
pub(super) fn translate_update_advancements(
    id: u32,
    payload: &[u8],
    layout: AdvancementLayout,
    items: Option<Items<'_>>,
    remaps: &RegistryRemaps,
) -> Option<Vec<u8>> {
    let mut cur = Cursor::new(payload);
    let mut out = Vec::with_capacity(payload.len() + 2);
    wire::write_varint(&mut out, id);
    let copy = |cur: &Cursor<&[u8]>, out: &mut Vec<u8>, from: usize| {
        out.extend_from_slice(&payload[from..cur.position() as usize]);
    };

    advance(&mut cur, 1)?; // reset
    let count = var_u32(&mut cur)?;
    copy(&cur, &mut out, 0);
    for _ in 0..count {
        let entry_at = cur.position() as usize;
        skip_utf(&mut cur)?; // id
        skip_optional(&mut cur, skip_utf)?; // parent
        copy(&cur, &mut out, entry_at);

        let mut display = Vec::new();
        let mut position = [0; 8];
        let shown = read_u8(&mut cur)? != 0 && {
            let text_at = cur.position() as usize;
            skip_nbt(&mut cur)?; // title
            skip_nbt(&mut cur)?; // description
            copy(&cur, &mut display, text_at);
            let icon = translate_icon(&mut cur, &mut display, layout, items, remaps)?;
            let tail_at = cur.position() as usize;
            varint_span(&mut cur)?; // type
            if read_i32(&mut cur)? & 1 != 0 {
                skip_utf(&mut cur)?; // background
            }
            copy(&cur, &mut display, tail_at);
            let position_at = cur.position() as usize;
            advance(&mut cur, 8)?; // x, y
            position.copy_from_slice(&payload[position_at..position_at + 8]);
            icon
        };

        let rest_at = cur.position() as usize;
        for _ in 0..var_u32(&mut cur)? {
            for _ in 0..var_u32(&mut cur)? {
                skip_utf(&mut cur)?; // requirement
            }
        }
        advance(&mut cur, 1)?; // sends telemetry
        out.push(u8::from(shown));
        if shown {
            out.extend_from_slice(&display);
        }
        out.extend_from_slice(&payload[rest_at..cur.position() as usize]);
        out.extend_from_slice(&position);
    }
    out.extend_from_slice(&payload[cur.position() as usize..]);
    if layout.append_show {
        out.push(1);
    }
    Some(out)
}

/// Writes a display's icon as a native `ItemStackTemplate`; `Some(false)`
/// (nothing written) when the native version lacks the item.
fn translate_icon(
    cur: &mut Cursor<&[u8]>,
    out: &mut Vec<u8>,
    layout: AdvancementLayout,
    items: Option<Items<'_>>,
    remaps: &RegistryRemaps,
) -> Option<bool> {
    let (item, count) = read_item_and_count(cur, layout.icon_count_first)?;
    let mut patch = Vec::new();
    match items {
        Some(items) => items.patch(cur, &mut patch)?,
        None => {
            let at = cur.position() as usize;
            Items::read(cur, |r| ItemCodec::native().read_patch(r, 0))?;
            patch.extend_from_slice(&cur.get_ref()[at..cur.position() as usize]);
        }
    }
    let Some(item) = remaps.remap(ClientRegistry::Item, item) else {
        return Some(false);
    };
    wire::write_varint(out, item);
    wire::write_varint(out, count as u32);
    out.extend_from_slice(&patch);
    Some(true)
}
