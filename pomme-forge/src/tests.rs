use pomme_protocol::codec::Reader;
use pomme_protocol::wire::{write_utf, write_varint};

use super::messages::{HANDSHAKE_CHANNEL, WRAPPER_CHANNEL, acknowledge, unwrap, wrap};
use super::*;

fn pack() -> (tempfile::TempDir, Pack) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("pack.json"),
        r#"{"format":1,"minecraft":"1.20.1","protocol":763,"loader":"forge",
        "loader_version":"47.4.0","mods":[{"id":"forge","version":"47.4.0"},
        {"id":"testmod","version":"1.0.0"}]}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("registries.json"),
        r#"{"registries":{"block":["air","stone",null,"testmod:machine"],
        "item":["air","testmod:gear"]}}"#,
    )
    .unwrap();
    let pack = Pack::load(dir.path()).unwrap();
    (dir, pack)
}

fn strings(out: &mut Vec<u8>, values: &[&str]) {
    write_varint(out, values.len() as u32);
    for value in values {
        write_utf(out, value);
    }
}

fn mod_list() -> Vec<u8> {
    let mut out = vec![1];
    strings(&mut out, &["forge", "testmod"]);
    write_varint(&mut out, 2);
    for value in ["fml:handshake", "FML3", "testmod:main", "1"] {
        write_utf(&mut out, value);
    }
    strings(&mut out, &["minecraft:block", "minecraft:item"]);
    strings(&mut out, &[]);
    out
}

fn registry(name: &str, entries: &[(&str, u32)]) -> Vec<u8> {
    let mut out = vec![3];
    write_utf(&mut out, name);
    out.push(1);
    write_varint(&mut out, entries.len() as u32);
    for (name, id) in entries {
        write_utf(&mut out, name);
        write_varint(&mut out, *id);
    }
    // One alias, one override, one blocked id.
    write_varint(&mut out, 1);
    write_utf(&mut out, "testmod:old");
    write_utf(&mut out, "testmod:gear");
    write_varint(&mut out, 1);
    write_utf(&mut out, "minecraft:stone");
    write_utf(&mut out, "testmod");
    write_varint(&mut out, 1);
    write_varint(&mut out, 2);
    out
}

const BLOCKS: &[(&str, u32)] = &[
    ("minecraft:air", 0),
    ("minecraft:stone", 1),
    ("testmod:machine", 3),
];
const ITEMS: &[(&str, u32)] = &[("minecraft:air", 0), ("testmod:gear", 1)];

fn send(handshake: &mut Handshake, message: &[u8]) -> Result<Answer, Error> {
    handshake.answer(WRAPPER_CHANNEL, &wrap(HANDSHAKE_CHANNEL, message))
}

#[test]
fn a_whole_handshake_completes() {
    let (_dir, pack) = pack();
    let mut h = Handshake::new(&pack);

    let mut mod_data = vec![5];
    write_varint(&mut mod_data, 1);
    for value in ["testmod", "Test Mod", "1.0.0"] {
        write_utf(&mut mod_data, value);
    }
    assert_eq!(send(&mut h, &mod_data), Ok(Answer::Silent));

    let Ok(Answer::Payload(reply)) = send(&mut h, &mod_list()) else {
        panic!("no mod list reply");
    };
    let (channel, reply) = unwrap(&reply).unwrap();
    assert_eq!(channel, HANDSHAKE_CHANNEL);
    let mut r = Reader::new(reply);
    assert_eq!(r.u8(), Ok(2));
    assert_eq!(r.list(9, |r| r.utf(256)), Ok(vec!["forge", "testmod"]));
    assert_eq!(
        r.list(9, |r| Ok((r.utf(256)?, r.utf(256)?))),
        Ok(vec![("fml:handshake", "FML3"), ("testmod:main", "1")])
    );
    assert_eq!(r.varint(), Ok(0));
    assert_eq!(r.remaining(), 0);

    let mut config = vec![4];
    write_utf(&mut config, "testmod-server.toml");
    write_varint(&mut config, 3);
    config.extend(b"a=1");
    let acknowledged = Ok(Answer::Payload(acknowledge()));
    assert_eq!(
        send(&mut h, &registry("minecraft:block", BLOCKS)),
        acknowledged
    );
    assert_eq!(h.finish(), Err(Error::Unverified("item")));
    assert_eq!(
        send(&mut h, &registry("minecraft:item", ITEMS)),
        acknowledged
    );
    assert_eq!(
        send(&mut h, &registry("minecraft:potion", &[("a:b", 9)])),
        acknowledged
    );
    assert_eq!(send(&mut h, &config), acknowledged);
    assert_eq!(h.finish(), Ok(()));
}

#[test]
fn different_ids_name_the_first_differences() {
    let (_dir, pack) = pack();
    let mut h = Handshake::new(&pack);
    let blocks = &[
        ("minecraft:air", 0),
        ("testmod:machine", 1),
        ("testmod:new", 2),
    ];
    let Err(Error::RegistryMismatch(text)) = send(&mut h, &registry("minecraft:block", blocks))
    else {
        panic!("accepted different ids");
    };
    assert_eq!(text, "the export has no block testmod:new");
    assert_eq!(h.finish(), Err(Error::Unverified("block")));
}

#[test]
fn other_channels_are_acknowledged_and_other_queries_are_not_understood() {
    let (_dir, pack) = pack();
    let mut h = Handshake::new(&pack);
    assert_eq!(
        h.answer(WRAPPER_CHANNEL, &wrap("testmod:main", &[1, 2, 3])),
        Ok(Answer::Payload(acknowledge()))
    );
    assert_eq!(send(&mut h, &[42]), Ok(Answer::Payload(acknowledge())));
    assert_eq!(
        h.answer("velocity:player_info", &[1]),
        Ok(Answer::NotUnderstood)
    );
}

#[test]
fn a_channel_mismatch_ends_the_login() {
    let (_dir, pack) = pack();
    let mut message = vec![6];
    write_varint(&mut message, 1);
    write_utf(&mut message, "testmod:main");
    write_utf(&mut message, "2");
    assert_eq!(
        send(&mut Handshake::new(&pack), &message),
        Err(Error::ChannelMismatch("testmod:main 2".into()))
    );
}

/// Every prefix of every message fails cleanly instead of being accepted.
#[test]
fn truncated_messages_are_refused() {
    let (_dir, pack) = pack();
    for message in [mod_list(), registry("minecraft:block", BLOCKS)] {
        for end in 0..message.len() {
            let result = send(&mut Handshake::new(&pack), &message[..end]);
            assert!(matches!(result, Err(Error::Malformed { .. })), "{end}");
        }
        let whole = wrap(HANDSHAKE_CHANNEL, &message);
        for end in 0..whole.len() {
            let result = Handshake::new(&pack).answer(WRAPPER_CHANNEL, &whole[..end]);
            assert!(matches!(result, Err(Error::Malformed { .. })), "{end}");
        }
    }
}

#[test]
fn forged_lengths_do_not_allocate() {
    let (_dir, pack) = pack();
    for id in [1, 5, 6] {
        let mut message = vec![id];
        write_varint(&mut message, u32::MAX);
        assert!(send(&mut Handshake::new(&pack), &message).is_err());
    }
    let mut snapshot = vec![3];
    write_utf(&mut snapshot, "minecraft:block");
    snapshot.push(1);
    write_varint(&mut snapshot, 0x7FFF_FFFF);
    assert!(send(&mut Handshake::new(&pack), &snapshot).is_err());
    // An id far past the export's is a difference, not an index.
    let far = registry("minecraft:block", &[("a:b", u32::MAX)]);
    assert!(matches!(
        send(&mut Handshake::new(&pack), &far),
        Err(Error::RegistryMismatch(_))
    ));
}

#[test]
fn endless_queries_are_cut_off() {
    let (_dir, pack) = pack();
    let mut h = Handshake::new(&pack);
    for _ in 0..MAX_QUERIES {
        h.answer("a:b", &[]).unwrap();
    }
    assert_eq!(h.answer("a:b", &[]), Err(Error::TooManyQueries));
}

#[test]
fn mod_differences_are_listed_both_ways() {
    let (_dir, pack) = pack();
    let server = [
        ModVersion {
            id: "testmod",
            name: "",
            version: "2.0.0",
        },
        ModVersion {
            id: "extra",
            name: "",
            version: "3",
        },
    ];
    assert_eq!(
        mod_differences(&pack, &server),
        [
            "extra 3 is only on the server",
            "forge 47.4.0 is only in the export",
            "testmod is 2.0.0, the export has 1.0.0",
        ]
    );
}

#[test]
fn the_address_carries_the_marker() {
    assert_eq!(mark_address("localhost"), "localhost\0FML3\0");
}

#[test]
fn other_ids_are_kept_for_the_next_login() {
    let (dir, pack) = pack();
    let blocks = registry(
        "minecraft:block",
        &[("minecraft:air", 0), ("testmod:machine", 1)],
    );
    let items = registry("minecraft:item", ITEMS);
    let login = |pack: &Pack| {
        let mut h = Handshake::new(pack);
        send(&mut h, &blocks).unwrap();
        send(&mut h, &items).unwrap();
        h.finish()
    };
    assert_eq!(login(&pack), Err(Error::Renumbered));
    let pack = Pack::load(dir.path()).unwrap();
    assert_eq!(pack.registries.id_of("block", "testmod:machine"), Some(1));
    assert_eq!(login(&pack), Ok(()));
}
