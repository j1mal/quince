//! Stacks as 1.20.1's mods send them in messages of their own: as a tag, or
//! as the game's packets had them, with the item numbered by the server.

use std::io::Cursor;

use pomme_item::ItemStack;
use pomme_protocol::item as wire;
use pomme_protocol::wire::write_varint;
use pomme_registry::Registry;
use pomme_registry::builtin::DataComponentKind;
use simdnbt::owned::{Nbt, NbtCompound};

use crate::recipe_table;

const TAG_BYTE: u8 = 1;
const TAG_STRING: u8 = 8;
const TAG_COMPOUND: u8 = 10;

/// The stack's own tag, from its first byte.
fn own_tag(stack: &ItemStack) -> Option<&[u8]> {
    let data = stack.as_present()?;
    let tag = data.component_patch.get(DataComponentKind::CustomData)?;
    (tag.first() == Some(&TAG_COMPOUND) && tag.len() > 2).then_some(tag)
}

fn old_name(stack: &ItemStack) -> String {
    let name = stack.as_present().map(|data| data.kind.to_string());
    recipe_table::old_name(name.as_deref().unwrap_or("minecraft:air"))
}

fn count(stack: &ItemStack) -> u8 {
    stack.count().clamp(0, 127) as u8
}

/// `{id, Count, tag}`, as `ItemStack.save` wrote it.
pub fn write_tag(stack: &ItemStack, out: &mut Vec<u8>) {
    let mut entry = |kind: u8, key: &str| {
        out.push(kind);
        out.extend((key.len() as u16).to_be_bytes());
        out.extend(key.as_bytes());
    };
    entry(TAG_COMPOUND, "");
    entry(TAG_STRING, "id");
    let name = old_name(stack);
    out.extend((name.len() as u16).to_be_bytes());
    out.extend(name.as_bytes());
    out.extend([TAG_BYTE, 0, 5]);
    out.extend(b"Count");
    out.push(count(stack));
    if let Some(tag) = own_tag(stack) {
        out.extend([TAG_COMPOUND, 0, 3]);
        out.extend(b"tag");
        out.extend(&tag[1..]);
    }
    out.push(0);
}

/// The server's number for the item; `None` for one it lacks.
pub fn number(stack: &ItemStack) -> Option<u32> {
    let name = old_name(stack);
    let short = name.strip_prefix("minecraft:").unwrap_or(&name);
    pomme_modpack::active()?.registries.id_of("item", short)
}

/// `FriendlyByteBuf.writeItem`; `None` for an item the server lacks.
pub fn write(stack: &ItemStack, out: &mut Vec<u8>) -> Option<()> {
    if stack.is_empty() {
        out.push(0);
        return Some(());
    }
    let id = number(stack)?;
    out.push(1);
    write_varint(out, id);
    out.push(count(stack));
    match own_tag(stack) {
        Some(tag) => {
            out.extend([TAG_COMPOUND, 0, 0]);
            out.extend(&tag[1..]);
        }
        None => out.push(0),
    }
    Some(())
}

/// Reads a stack's tag at `from` as one of the item, for who writes the count
/// elsewhere: the tag's is a byte, in which 128 is less than nothing. An
/// unknown item is an empty stack.
pub fn read_one(from: &mut Cursor<&[u8]>) -> Option<ItemStack> {
    match simdnbt::owned::read(from).ok()? {
        Nbt::Some(tag) => Some(some_of_tag(&tag, 1)),
        Nbt::None => Some(ItemStack::Empty),
    }
}

pub fn of_tag(tag: &NbtCompound) -> ItemStack {
    some_of_tag(tag, tag.byte("Count").unwrap_or(1).into())
}

fn some_of_tag(tag: &NbtCompound, count: i32) -> ItemStack {
    let name = tag.string("id").map(|name| name.to_string());
    let Some(name) = name else {
        return ItemStack::Empty;
    };
    let Some(kind) = recipe_table::item_named(&name) else {
        return ItemStack::Empty;
    };
    let patch = match tag.compound("tag") {
        Some(own) => super::translate::item_patch(&name, own),
        None => wire::ComponentPatch::default(),
    };
    ItemStack::from_wire(&wire::ItemStack {
        item: kind.to_u32(),
        count,
        patch,
    })
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    #[test]
    fn a_stack_is_its_tag() {
        let mut out = Vec::new();
        write_tag(&ItemStack::new(ItemKind::ShortGrass, 5), &mut out);
        assert_eq!(&out[..5], [10, 0, 0, 8, 0]);
        assert!(out.windows(15).any(|part| part == b"minecraft:grass"));
        let back = read_one(&mut Cursor::new(&out)).unwrap();
        assert_eq!(back, ItemStack::new(ItemKind::ShortGrass, 1));
        let Ok(Nbt::Some(tag)) = simdnbt::owned::read(&mut Cursor::new(&out[..])) else {
            panic!("not a tag");
        };
        assert_eq!(of_tag(&tag), ItemStack::new(ItemKind::ShortGrass, 5));
        out.clear();
        write_tag(&ItemStack::Empty, &mut out);
        assert_eq!(read_one(&mut Cursor::new(&out)), Some(ItemStack::Empty));
        assert_eq!(read_one(&mut Cursor::new(&out[..9])), None);
    }
}
