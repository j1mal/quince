//! Mods that change how fast a block breaks. The server counts with it, so a
//! client that doesn't know breaks the block too early and gets it back:
//! `dig_speeds` in `modded/compat/<mod>.json`.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::DVec3;
use pomme_item::ItemStackData;
use serde::Deserialize;

use crate::compat::FILES;
use crate::player::inventory::item_resource_name;
use crate::position::BlockPos;
use crate::world::block::BlockTags;

/// Names, or how they start when the last sign is a `:` or `_`.
#[derive(Debug, Default, Deserialize)]
struct Names(Vec<String>);

impl Names {
    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|known| {
            known == name || known.ends_with([':', '_']) && name.starts_with(known.as_str())
        })
    }
}

/// One of the rules, in the order the server goes through them.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Rule {
    /// Tools that get faster, or slower, from half to two and a half times as
    /// they wear.
    Worn {
        tools: Names,
        #[serde(default)]
        slower: bool,
    },
    /// Blocks on which only some tools count.
    Blunt(Blunt),
    /// Blocks that count as this hard.
    Hardness(HashMap<String, f32>),
    /// Blocks that break as fast with any tool.
    Fixed(HashMap<String, f32>),
    /// An item that lengthens the reach, but not for digging.
    ShortReach(ShortReach),
    /// Whoever carries a block or creature can't dig.
    NotCarrying,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShortReach {
    /// In either hand.
    item: String,
    /// How much of the reach doesn't count.
    less: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Blunt {
    blocks: Names,
    tag: String,
    but_tag: String,
    tools: Names,
    /// The message that switches it on, as its first byte says.
    channel: String,
    message: u8,
    #[serde(skip)]
    on: AtomicBool,
}

/// What is dug, with what.
pub(super) struct Dig<'a> {
    pub block: &'a str,
    pub hardness: f32,
    pub tags: &'a BlockTags,
    pub held: Option<&'a ItemStackData>,
    /// `ItemStack.isCorrectToolForDrops`.
    pub correct: bool,
}

/// What can keep a player from digging at all.
#[derive(Default)]
pub(super) struct Digger {
    pub hands: [Option<String>; 2],
    pub eye: DVec3,
    pub reach: f64,
    pub carrying: bool,
}

impl Digger {
    /// Whether nothing happens to the block at `pos`: the arm swings, but the
    /// speed is 0.
    pub fn is_stopped(&self, pos: BlockPos) -> bool {
        self.is_stopped_by(&ALL, pos)
    }

    fn is_stopped_by(&self, rules: &[Rule], pos: BlockPos) -> bool {
        rules.iter().any(|rule| match rule {
            Rule::NotCarrying => self.carrying,
            Rule::ShortReach(short) => {
                // The mod measures to the middle of the block's bottom.
                let to = DVec3::new(pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5);
                let holds = |hand: &Option<String>| hand.as_ref() == Some(&short.item);
                self.hands.iter().any(holds) && self.eye.distance(to) > self.reach - short.less
            }
            _ => false,
        })
    }
}

static ALL: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let Some(pack) = pomme_modpack::active() else {
        return Vec::new();
    };
    load(|name| pack.has_mod(name))
});

fn load(has: impl Fn(&str) -> bool) -> Vec<Rule> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        dig_speeds: Vec<Rule>,
    }
    let read = |(name, json): &(&str, &str)| match serde_json::from_str::<File>(json) {
        Ok(file) => file.dig_speeds,
        Err(error) => {
            tracing::error!("Dig speeds of {name}: {error}");
            Vec::new()
        }
    };
    let own = FILES.iter().filter(|(name, _)| has(name));
    own.flat_map(read).collect()
}

/// Takes message `kind` of a mod's `channel`.
pub fn hear(channel: &str, kind: u8, body: &[u8]) {
    hear_by(&ALL, channel, kind, body);
}

fn hear_by(rules: &[Rule], channel: &str, kind: u8, body: &[u8]) {
    for rule in rules {
        if let Rule::Blunt(blunt) = rule
            && blunt.message == kind
            && blunt.channel == channel
            && let Some(&on) = body.first()
        {
            blunt.on.store(on != 0, Ordering::Relaxed);
        }
    }
}

/// `speed` as the pack's mods change it, Forge's `BreakSpeed`.
pub(super) fn changed(speed: f32, dig: &Dig) -> f32 {
    changed_by(&ALL, speed, dig)
}

fn changed_by(rules: &[Rule], speed: f32, dig: &Dig) -> f32 {
    rules
        .iter()
        .fold(speed, |speed, rule| rule.apply(speed, dig))
}

impl Rule {
    fn apply(&self, speed: f32, dig: &Dig) -> f32 {
        let tool = dig.held.map(|stack| item_resource_name(stack.kind));
        match self {
            Self::Worn { tools, slower } => {
                let worn = dig.held.and_then(ItemStackData::durability);
                let Some((damage, max)) = worn.filter(|&(_, max)| max > 0) else {
                    return speed;
                };
                if !tool.is_some_and(|tool| tools.has(&tool)) {
                    return speed;
                }
                let times = 2.0 * damage as f32 / max as f32 + 0.5;
                if *slower {
                    speed / times
                } else {
                    speed * times
                }
            }
            Self::Blunt(blunt) => {
                let hard = blunt.blocks.has(dig.block) || dig.tags.contains(&blunt.tag, dig.block);
                let own = tool.is_none_or(|tool| blunt.tools.has(&tool));
                let blunted = blunt.on.load(Ordering::Relaxed)
                    && dig.correct
                    && !own
                    && hard
                    && !dig.tags.contains(&blunt.but_tag, dig.block);
                if blunted { 1.0 } else { speed }
            }
            Self::Hardness(blocks) => match blocks.get(dig.block) {
                Some(&as_hard) if as_hard > 0.0 => speed * dig.hardness / as_hard,
                _ => speed,
            },
            Self::Fixed(blocks) => blocks.get(dig.block).copied().unwrap_or(speed),
            // Digger's.
            Self::ShortReach(_) | Self::NotCarrying => speed,
        }
    }
}

#[cfg(test)]
mod tests {
    use pomme_registry::builtin::ItemKind;

    use super::*;

    fn dig<'a>(block: &'a str, hardness: f32, held: Option<&'a ItemStackData>) -> Dig<'a> {
        Dig {
            block,
            hardness,
            tags: BlockTags::empty(),
            held,
            correct: true,
        }
    }

    #[test]
    fn a_normal_tool_is_blunt_once_the_server_says_so() {
        let rules = load(|name| name.starts_with("aether"));
        let shovel = ItemStackData::new(ItemKind::IronShovel, 1);
        let grass = dig("aether:aether_grass_block", 0.2, Some(&shovel));
        // The Redux has it as hard as the game's own grass.
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(near(changed_by(&rules, 6.0, &grass), 2.0));
        hear_by(&rules, "aether:main", 21, &[1]);
        assert!(near(changed_by(&rules, 6.0, &grass), 1.0 / 3.0));
        // Not the game's blocks, nor a hand.
        assert_eq!(
            changed_by(&rules, 6.0, &dig("dirt", 0.5, Some(&shovel))),
            6.0
        );
        let hand = dig("aether:skyroot_log", 2.0, None);
        assert_eq!(changed_by(&rules, 1.0, &hand), 1.0);
        hear_by(&rules, "aether:main", 21, &[0]);
        assert!(near(changed_by(&rules, 6.0, &grass), 2.0));
    }

    #[test]
    fn a_long_reach_or_full_hands_may_not_dig() {
        let rules = load(|name| ["carryon", "whatareyouvotingfor"].contains(&name));
        let mut digger = Digger {
            hands: [None, Some("whatareyouvotingfor:crab_claw".into())],
            eye: DVec3::new(0.5, 1.6, 0.5),
            reach: 7.5,
            carrying: false,
        };
        let stops = |digger: &Digger, z| digger.is_stopped_by(&rules, BlockPos { x: 0, y: 0, z });
        assert!(!stops(&digger, 5));
        assert!(stops(&digger, 6));
        digger.hands = [None, None];
        assert!(!stops(&digger, 6));
        digger.carrying = true;
        assert!(stops(&digger, 1));
        assert!(!digger.is_stopped_by(&[], BlockPos { x: 0, y: 0, z: 1 }));
    }

    #[test]
    fn names_may_be_the_start_of_many() {
        let names = Names(vec!["a:".into(), "b:storm_".into(), "c:one".into()]);
        for name in ["a:any", "b:storm_axe", "c:one"] {
            assert!(names.has(name), "{name}");
        }
        for name in ["b:axe", "c:one_more", "stone"] {
            assert!(!names.has(name), "{name}");
        }
    }

    #[test]
    fn worn_tools_are_faster_or_slower() {
        let mut pickaxe = ItemStackData::new(ItemKind::IronPickaxe, 1);
        let tools = || Names(vec![item_resource_name(ItemKind::IronPickaxe).to_string()]);
        let speed = |pickaxe: &ItemStackData, slower| {
            let rule = Rule::Worn {
                tools: tools(),
                slower,
            };
            rule.apply(6.0, &dig("stone", 1.5, Some(pickaxe)))
        };
        assert_eq!(speed(&pickaxe, false), 3.0);
        assert_eq!(speed(&pickaxe, true), 12.0);
        let (_, max) = pickaxe.durability().unwrap();
        pickaxe = pickaxe.with(&pomme_item::components::Damage { amount: max });
        assert_eq!(speed(&pickaxe, false), 15.0);
    }
}
