use crossbeam_channel::Receiver;
use pomme_item::ItemStack;
use pomme_item::components::CustomData;
use pomme_protocol::commands::{self, ArgumentType, NodeStub, StringType};
use pomme_protocol::player::{self, PlayerPacket};
use pomme_registry::builtin::MenuKind;

use super::*;
use crate::entity::MetaValue;
use crate::net::NetworkEvent;
use crate::net::registry_holder::RegistryHolder;

const PROTOCOL: i32 = 763;

/// `{a: 1b}` as 1.20.1 writes it, with an empty root name.
const NBT: [u8; 9] = [TAG_COMPOUND, 0, 0, 1, 0, 1, b'a', 1, 0];

/// Runs `body` in a session with a pack active, which lasts for the process,
/// so the test named `test` runs itself again in one of its own.
fn with_pack(test: &str, body: impl FnOnce(&TranslationSession)) {
    const CHILD: &str = "POMME_MODDED_TEST";
    if std::env::var_os(CHILD).is_none() {
        let (_, module) = module_path!().split_once("::").unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([&format!("{module}::{test}"), "--exact"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && text.contains("1 passed"),
            "{text}"
        );
        return;
    }
    assert!(pomme_modpack::activate(Pack::for_tests(&[
        ("item", &["air", "mod:gear", "stone"]),
        (
            "entity_type",
            &[
                "pig",
                "mod:golem",
                "player",
                "experience_orb",
                "biomesoplenty:chest_boat",
                "boat"
            ]
        ),
        ("menu", &["mod:press", "anvil"]),
        ("mob_effect", &["", "speed", "mod:curse"]),
        ("enchantment", &["sharpness", "mod:reaping"]),
        ("attribute", &["generic.max_health", "forge:swim_speed"]),
        (
            "command_argument_type",
            &["brigadier:bool", "mod:thing", "forge:enum"]
        ),
    ])));
    crate::version::set_session_protocol(PROTOCOL);
    body(&TranslationSession::for_protocol(PROTOCOL).unwrap());
}

fn wire_id(direction: Direction, name: &str) -> u32 {
    required_id(
        PacketTable::for_protocol(PROTOCOL).unwrap(),
        Phase::Game,
        direction,
        name,
    )
}

/// The native frame the wire packet `name` becomes: its id and payload.
fn translate(session: &TranslationSession, name: &str, payload: &[u8]) -> Option<(u32, Vec<u8>)> {
    let mut frame = Vec::new();
    wire::write_varint(&mut frame, wire_id(Direction::Clientbound, name));
    frame.extend_from_slice(payload);
    let frame = session.translate_game_frame(frame.into())?;
    let mut at = 0;
    let id = wire::read_varint(&frame, &mut at)?;
    Some((id, frame[at..].to_vec()))
}

fn only<T>(events: &Receiver<T>) -> T {
    let event = events.try_recv().unwrap();
    assert!(events.is_empty());
    event
}

fn container_event(session: &TranslationSession, name: &str, payload: &[u8]) -> NetworkEvent {
    let (id, payload) = translate(session, name, payload).unwrap();
    let (tx, rx) = crossbeam_channel::unbounded();
    crate::net::container_wire::handle_raw_container_packet(id, &payload, &tx)
        .unwrap()
        .unwrap();
    only(&rx)
}

/// An `fml:play` message as `custom_payload` carries it.
fn forge(message: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    wire::write_utf(&mut payload, "fml:play");
    payload.extend_from_slice(message);
    payload
}

#[test]
fn an_item_keeps_its_name_and_nbt_both_ways() {
    with_pack("an_item_keeps_its_name_and_nbt_both_ways", |session| {
        // Container, state, one slot: three gears; then a carried stone.
        let mut payload = vec![0, 5, 1, 1, 1, 3];
        payload.extend_from_slice(&NBT);
        payload.extend_from_slice(&[1, 2, 1, 0]);
        let NetworkEvent::ContainerContent { items, carried, .. } =
            container_event(session, "container_set_content", &payload)
        else {
            panic!("container content");
        };
        let ItemStack::Present(gear) = &items[0] else {
            panic!("the gear is there");
        };
        assert_eq!((gear.kind.to_str(), gear.count), ("mod:gear", 3));
        assert!(gear.component::<CustomData>().is_some());
        assert_eq!(crate::lang::item_display_name(gear.kind), "Gear");
        assert_eq!(carried.kind().to_str(), "minecraft:stone");
        assert!(carried.as_present().unwrap().component_patch.is_empty());

        let mut packet = GamePacket::SetCreativeModeSlot {
            slot: 36,
            stack: items[0].to_wire(),
        };
        session.remap_outbound(&mut packet);
        let mut sent = Vec::new();
        let id = wire_id(Direction::Serverbound, "set_creative_mode_slot");
        wire::write_varint(&mut sent, id);
        sent.extend_from_slice(&[0, 36, 1, 1, 3]);
        sent.extend_from_slice(&NBT);
        assert_eq!(
            session.translate_outbound_game_frame(packet.encode()),
            [sent]
        );
    });
}

/// What Forge's spawn message of entity 9, of type `wire_type`, sends on.
fn spawned(session: &TranslationSession, wire_type: u8) -> NetworkEvent {
    let mut message = vec![0, wire_type, 0, 0, 0, 9];
    message.extend_from_slice(&[7; 16]); // uuid
    for at in [1.0f64, 2.0, 3.0] {
        message.extend_from_slice(&at.to_be_bytes());
    }
    message.extend_from_slice(&[0; 3 + 6]); // angles, velocity
    message.extend_from_slice(&[2, 0xAB, 0xCD]); // the mod's own data
    let (id, payload) = translate(session, "custom_payload", &forge(&message)).unwrap();
    let (tx, rx) = crossbeam_channel::unbounded();
    crate::net::entity_wire::handle_raw_entity_packet(id, &payload, &tx)
        .unwrap()
        .unwrap();
    only(&rx)
}

/// A 1.20.1 boat of its type 3, with its left paddle and a bubble column's
/// time after it.
const BOAT_DATA: [u8; 14] = [9, 8, 1, 5, 11, 1, 3, 12, 8, 1, 14, 1, 7, 0xFF];
const NATIVE_BOAT_DATA: [u8; 14] = [
    9,
    8,
    1,
    5,
    crate::entity::modded::VARIANT_INDEX,
    1,
    3,
    11,
    8,
    1,
    13,
    1,
    7,
    0xFF,
];

#[test]
fn a_declared_entity_is_a_vanilla_kind_with_a_look() {
    with_pack(
        "a_declared_entity_is_a_vanilla_kind_with_a_look",
        |session| {
            let NetworkEvent::EntitySpawned {
                entity_type, look, ..
            } = spawned(session, 4)
            else {
                panic!("a spawn");
            };
            assert_eq!(entity_type, EntityKind::OakChestBoat);
            assert!(look.is_some());
            let (_, payload) = translate(session, "set_entity_data", &BOAT_DATA).unwrap();
            assert_eq!(payload, NATIVE_BOAT_DATA);
        },
    );
}

#[test]
fn a_vanilla_boat_spawns_and_gets_its_wood_later() {
    with_pack("a_vanilla_boat_spawns_and_gets_its_wood_later", |session| {
        let NetworkEvent::EntitySpawned {
            entity_type,
            look: None,
            ..
        } = spawned(session, 5)
        else {
            panic!("a spawn");
        };
        assert_eq!(entity_type, EntityKind::OakBoat);
        let (_, payload) = translate(session, "set_entity_data", &BOAT_DATA).unwrap();
        assert_eq!(payload, NATIVE_BOAT_DATA);
    });
}

#[test]
fn a_modded_entity_is_an_interaction() {
    with_pack("a_modded_entity_is_an_interaction", |session| {
        let (tx, rx) = crossbeam_channel::unbounded();
        let NetworkEvent::EntitySpawned {
            id,
            entity_type,
            position,
            look: None,
            ..
        } = spawned(session, 1)
        else {
            panic!("a spawn");
        };
        assert_eq!((id, entity_type), (9, EntityKind::Interaction));
        assert_eq!((position.x, position.y, position.z), (1.0, 2.0, 3.0));

        // Its health, a float at 9, would be an interaction's height.
        let data = [9, 9, 3, 0x41, 0xA0, 0, 0, 0, 0, 1, 0xFF];
        let (id, payload) = translate(session, "set_entity_data", &data).unwrap();
        crate::net::entity_data::handle_raw_entity_data(
            id,
            &payload,
            &RegistryHolder::default(),
            &tx,
        )
        .unwrap()
        .unwrap();
        while let Ok(event) = rx.try_recv() {
            assert!(!matches!(
                event,
                NetworkEvent::EntityData {
                    value: MetaValue::Float(_),
                    ..
                }
            ));
        }
        assert_eq!(payload, [9, 0, 0, 1, 0xFF]);
    });
}

/// Only a mob's entry 9 is its health, and it is passed on once.
#[test]
fn a_recorded_mob_has_its_health() {
    let mut placeholder = Placeholder::new(u32::MAX);
    let health = 20f32.to_be_bytes();
    let written = |placeholder: &mut Placeholder| {
        let mut out = Vec::new();
        placeholder.set(9, &health);
        placeholder.write_look(&mut out);
        out
    };
    assert!(written(&mut placeholder).is_empty());

    let recording = crate::entity::recorded::tests::recording(0).unwrap();
    placeholder.recording = Some(Box::leak(Box::new(recording)));
    let index = crate::entity::modded::HEALTH_INDEX;
    assert_eq!(written(&mut placeholder), [index, 3, 0x41, 0xA0, 0, 0]);
    let mut again = Vec::new();
    placeholder.write_look(&mut again);
    assert!(again.is_empty());
}

#[test]
fn a_forge_menu_opens_as_its_own_kind() {
    with_pack("a_forge_menu_opens_as_its_own_kind", |session| {
        let mut message = vec![1, 0, 4]; // open, mod:press, window 4
        wire::write_utf(&mut message, r#"{"text":"Press"}"#);
        message.extend_from_slice(&[1, 0xAB]);
        let NetworkEvent::OpenScreen {
            container_id,
            menu_type,
            title,
        } = container_event(session, "custom_payload", &forge(&message))
        else {
            panic!("a screen");
        };
        assert_eq!((container_id, title.as_str()), (4, "Press"));
        assert_eq!(menu_type.to_str(), "mod:press");
        assert_eq!(session.take_menu_data(), Some(vec![0xAB]));

        let mut anvil = vec![4, 1];
        wire::write_utf(&mut anvil, r#"{"text":""}"#);
        assert!(matches!(
            container_event(session, "open_screen", &anvil),
            NetworkEvent::OpenScreen {
                menu_type: MenuKind::Anvil,
                ..
            }
        ));
    });
}

#[test]
fn what_only_a_mod_reads_is_left_out_alone() {
    with_pack("what_only_a_mod_reads_is_left_out_alone", |session| {
        // A pig's flags, then a value of an unknown serializer.
        let data = [3, 0, 0, 1, 17, 0x80, 2, 5, 5, 0xFF];
        let (_, payload) = translate(session, "set_entity_data", &data).unwrap();
        assert_eq!(payload, [3, 0, 0, 1, 0xFF]);

        // Forge's swim speed, then max health.
        let mut attributes = vec![3, 2];
        for name in ["forge:swim_speed", "minecraft:generic.max_health"] {
            wire::write_utf(&mut attributes, name);
            attributes.extend_from_slice(&20f64.to_be_bytes());
            attributes.push(0);
        }
        let (_, payload) = translate(session, "update_attributes", &attributes).unwrap();
        let mut reader = Reader::new(&payload);
        let Some(Ok(PlayerPacket::Attributes { snapshots, .. })) =
            player::read("update_attributes", &mut reader)
        else {
            panic!("attributes");
        };
        let [health] = &snapshots[..] else {
            panic!("one attribute");
        };
        assert_eq!(
            RegistryTable::native().name_of(ClientRegistry::Attribute, health.attribute),
            Some("max_health")
        );
        assert_eq!(health.base, 20.0);

        // What Forge had before the game did.
        let mut attributes = vec![3, 2];
        for (name, base) in [
            ("forge:block_reach", 6.5),
            ("forge:step_height_addition", 0.4),
        ] {
            wire::write_utf(&mut attributes, name);
            attributes.extend_from_slice(&f64::to_be_bytes(base));
            attributes.push(0);
        }
        let (_, payload) = translate(session, "update_attributes", &attributes).unwrap();
        let mut reader = Reader::new(&payload);
        let Some(Ok(PlayerPacket::Attributes { snapshots, .. })) =
            player::read("update_attributes", &mut reader)
        else {
            panic!("attributes");
        };
        let name = |id| RegistryTable::native().name_of(ClientRegistry::Attribute, id);
        let read = snapshots.iter().map(|it| (name(it.attribute), it.base));
        assert_eq!(
            read.collect::<Vec<_>>(),
            [
                (Some("block_interaction_range"), 6.5),
                (Some("step_height"), 1.0)
            ]
        );

        let effect = |id| translate(session, "remove_mob_effect", &[3, id]);
        let speed = MobEffect::Speed.to_u32() as u8;
        assert_eq!(effect(1).unwrap().1, [3, speed]);
        // A mod's come after vanilla's.
        let curse = crate::mob_effect::MOB_EFFECTS.len() as u8;
        assert_eq!(effect(2).unwrap().1, [3, curse]);
        let info = crate::mob_effect::info(curse.into()).unwrap();
        assert_eq!(info.parts(), ("mod", "curse"));
        assert!(crate::mob_effect::info(u32::from(curse) + 1).is_none());
        assert_eq!(effect(3), None);
    });
}

#[test]
fn a_modded_argument_reads_as_a_word() {
    with_pack("a_modded_argument_reads_as_a_word", |session| {
        // The root, over an executable argument `x` of the given parser.
        let commands = |parser: &[u8]| {
            let mut payload = vec![2, 0, 1, 1, 6, 0, 1, b'x'];
            payload.extend_from_slice(parser);
            payload.push(0);
            let (_, payload) = translate(session, "commands", &payload)?;
            commands::read("commands", &mut Reader::new(&payload))?.ok()
        };
        // No properties, an enum's class, and some only the mod can read.
        for parser in [&[1][..], &[2, 3, b'a', b'.', b'B'], &[1, 0, 0, 0]] {
            let tree = commands(parser).unwrap();
            assert!(matches!(
                &tree.nodes[1].stub,
                NodeStub::Argument {
                    argument: ArgumentType::String(StringType::SingleWord),
                    ..
                }
            ));
        }
        // A packet that never reads on is dropped.
        assert!(commands(&[&[1][..], &[9; 80]].concat()).is_none());
    });
}

#[test]
fn a_modded_arguments_properties_end_where_the_next_node_starts() {
    let test = "a_modded_arguments_properties_end_where_the_next_node_starts";
    with_pack(test, |session| {
        // The root over `x`, whose type has a flag and two doubles, over the
        // literal `go`.
        let mut payload = vec![3, 0, 1, 1, 2, 1, 2, 1, b'x', 1, 7];
        payload.extend_from_slice(&0f64.to_be_bytes());
        payload.extend_from_slice(&64f64.to_be_bytes());
        payload.extend_from_slice(&[5, 0, 2, b'g', b'o', 0]);
        let (_, payload) = translate(session, "commands", &payload).unwrap();
        let tree = commands::read("commands", &mut Reader::new(&payload))
            .unwrap()
            .unwrap();
        assert!(matches!(&tree.nodes[2].stub, NodeStub::Literal { name } if name == "go"));
    });
}

/// A 1.20.1 chunk of one section with more kinds of block than a palette
/// holds: `GlobalPalette` sizes a byte it doesn't write.
#[test]
fn a_direct_section_is_padded_by_a_byte_more() {
    let mut section = vec![0, 1, 15];
    let longs = 4096usize.div_ceil(64 / 15);
    wire::write_varint(&mut section, longs as u32);
    section.resize(section.len() + longs * 8, 0);
    section.extend_from_slice(&[0, 1, 0]); // one biome, no longs
    let chunk = |padding: usize| {
        let mut payload = vec![0; 8];
        payload.push(0); // no heightmaps
        wire::write_varint(&mut payload, (section.len() + padding) as u32);
        payload.extend_from_slice(&section);
        payload.resize(payload.len() + padding, 0);
        payload.push(0); // no block entities
        translate_chunk(1, &payload, true, true, SectionPadding::EntrySized)
    };
    assert!(chunk(1).is_some());
    assert!(chunk(0).is_none());
}

#[test]
fn data_a_mod_added_is_taken_out_and_the_rest_moves_down() {
    let added = AddedData(&[15, 18]);
    let vanilla = [14, 15, 16, 17, 18, 19].map(|index| added.vanilla(index));
    assert_eq!(
        vanilla,
        [Some(14), None, Some(15), Some(16), None, Some(17)]
    );
}

/// A named, damaged and enchanted gear: what 1.20.1 keeps in its tag.
#[test]
fn an_items_tag_becomes_the_components_it_stood_for() {
    use pomme_item::components::{CustomName, Damage, Enchantments, Lore};
    use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
    with_pack(
        "an_items_tag_becomes_the_components_it_stood_for",
        |session| {
            let map = |values: Vec<(&str, NbtTag)>| {
                let values = values.into_iter().map(|(key, value)| (key.into(), value));
                NbtCompound::from_values(values.collect())
            };
            let enchantment = |id: &str, level| {
                map(vec![
                    ("id", NbtTag::String(id.into())),
                    ("lvl", NbtTag::Short(level)),
                ])
            };
            let enchantments = NbtList::Compound(vec![
                enchantment("mod:reaping", 2),
                enchantment("mod:unknown", 1),
            ]);
            let lore = NbtList::String(vec![r#"{"text":"one"}"#.into(), "not json".into()]);
            let tag = map(vec![
                ("Damage", NbtTag::Int(7)),
                ("Enchantments", NbtTag::List(enchantments)),
                (
                    "display",
                    NbtTag::Compound(map(vec![
                        ("Name", NbtTag::String(r#"{"text":"Blade"}"#.into())),
                        ("Lore", NbtTag::List(lore)),
                    ])),
                ),
            ]);
            // Container, state, one slot: the gear; then nothing carried.
            let mut payload = vec![0, 5, 1, 1, 1, 1, 10, 0, 0];
            let mut body = Vec::new();
            NbtTag::Compound(tag).write(&mut body);
            payload.extend_from_slice(&body[1..]);
            payload.push(0);
            let NetworkEvent::ContainerContent { items, .. } =
                container_event(session, "container_set_content", &payload)
            else {
                panic!("container content");
            };
            let ItemStack::Present(gear) = &items[0] else {
                panic!("the gear is there");
            };
            assert_eq!(gear.component::<Damage>(), Some(Damage { amount: 7 }));
            let levels = gear.component::<Enchantments>().unwrap().levels;
            assert_eq!(levels.len(), 1);
            assert_eq!(levels[0].1, 2);
            assert!(gear.component::<CustomName>().is_some());
            assert_eq!(gear.component::<Lore>().unwrap().lines.len(), 1);
        },
    );
}
