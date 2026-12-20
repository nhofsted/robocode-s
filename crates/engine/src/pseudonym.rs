// SPDX-License-Identifier: EPL-2.0

//! Pseudonyms: hidden enemy names that look like real ones (`BattleRules::pseudonyms`).
//!
//! Classic hides an enemy's name as `#<index>`. Some robots take a name apart, as
//! `name.substring(0, name.indexOf("."))`, and crash on a name without a package
//! (pe.SandboxDT, 2026-12-20). A pseudonym has a real name's shape instead:
//! `<author>.<package>.<Adjective><Noun> <version>`, e.g. `vt.harbor.WaryHeron 1.4`.
//!
//! - **Fixed word lists.** The lists below are part of the drawing: changing one changes
//!   battles, so they never change. They were cleared once (2026-12-20) of words that
//!   spelled a real robot's class name (`Toad`, `Hollow`, ...); there is no list of real
//!   robots or authors to keep up to date, so a pseudonym can still happen to name a
//!   real robot or author package (ADR 0034).
//! - **Deterministic.** Drawn from the battle seed with a generator of its own, so the
//!   battle's `Random` draws stay as they were and a re-run of a battle sees the same
//!   pseudonyms. One per robot for the whole battle; a new battle draws new ones.

/// SplitMix64: a 64-bit generator, separate from the battle's `java.util.Random`.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a>(&mut self, words: &[&'a str]) -> &'a str {
        words[self.below(words.len())]
    }
}

/// Keeps the pseudonyms' draws apart from anything else drawn from the seed ("PSEUDONY").
const DOMAIN: u64 = 0x5053_4555_444F_4E59;

/// The pseudonyms of a battle's robots, in robot index order: all different, and none
/// a participant's real name.
pub fn pseudonyms(seed: i64, real_names: &[&str]) -> Vec<String> {
    let mut random = SplitMix(seed as u64 ^ DOMAIN);
    let mut names: Vec<String> = Vec::with_capacity(real_names.len());
    let mut classes: Vec<String> = Vec::with_capacity(real_names.len());
    while names.len() < real_names.len() {
        let (name, class) = draw(&mut random);
        if !classes.contains(&class) && !real_names.contains(&name.as_str()) {
            names.push(name);
            classes.push(class);
        }
    }
    names
}

/// One pseudonym and its class name.
fn draw(random: &mut SplitMix) -> (String, String) {
    let len = 2 + random.below(2);
    let author: String = (0..len)
        .map(|_| char::from(b'a' + random.below(26) as u8))
        .collect();
    let package = random.pick(SUB_PACKAGES);
    let class = format!("{}{}", random.pick(ADJECTIVES), random.pick(NOUNS));
    // Versions as robots have them: 0.1 to 3.9, a third of them with a patch number.
    let major = random.below(4);
    let minor = random.below(10) + usize::from(major == 0);
    let version = if random.below(3) == 0 {
        format!("{major}.{minor}.{}", random.below(10))
    } else {
        format!("{major}.{minor}")
    };
    (format!("{author}.{package}.{class} {version}"), class)
}

/// First word of a class name.
const ADJECTIVES: &[&str] = &[
    "Amber",
    "Ample",
    "Arctic",
    "Ashen",
    "Autumn",
    "Balmy",
    "Bitter",
    "Bland",
    "Bleak",
    "Blunt",
    "Bold",
    "Brash",
    "Breezy",
    "Briny",
    "Brisk",
    "Brittle",
    "Burly",
    "Calm",
    "Candid",
    "Chilly",
    "Civil",
    "Cloudy",
    "Clumsy",
    "Coastal",
    "Cobalt",
    "Coral",
    "Cozy",
    "Crisp",
    "Curly",
    "Dainty",
    "Damp",
    "Dapper",
    "Dreary",
    "Drowsy",
    "Dusty",
    "Eager",
    "Early",
    "Earnest",
    "Easy",
    "Elder",
    "Elfin",
    "Faint",
    "Fair",
    "Fancy",
    "Feral",
    "Fickle",
    "Fizzy",
    "Flaky",
    "Fluffy",
    "Foggy",
    "Fond",
    "Frank",
    "Frosty",
    "Frugal",
    "Fuzzy",
    "Gentle",
    "Giddy",
    "Gilded",
    "Glassy",
    "Gleeful",
    "Gloomy",
    "Glossy",
    "Grassy",
    "Gritty",
    "Gruff",
    "Grumpy",
    "Hardy",
    "Hasty",
    "Hazy",
    "Hearty",
    "Homely",
    "Humble",
    "Husky",
    "Icy",
    "Idle",
    "Inky",
    "Jaunty",
    "Jolly",
    "Jovial",
    "Keen",
    "Kindly",
    "Knotty",
    "Lanky",
    "Lavish",
    "Leafy",
    "Lean",
    "Lemon",
    "Level",
    "Limber",
    "Lively",
    "Lofty",
    "Loyal",
    "Lumbering",
    "Lumpy",
    "Mellow",
    "Messy",
    "Mighty",
    "Mild",
    "Minty",
    "Misty",
    "Modest",
    "Mossy",
    "Muddy",
    "Murky",
    "Musty",
    "Narrow",
    "Neat",
    "Nifty",
    "Nimble",
    "Noble",
    "Odd",
    "Olive",
    "Patient",
    "Peppery",
    "Perky",
    "Plain",
    "Plucky",
    "Plump",
    "Polite",
    "Portly",
    "Prim",
    "Proud",
    "Quaint",
    "Quiet",
    "Rainy",
    "Rapid",
    "Rosy",
    "Rowdy",
    "Rugged",
    "Rustic",
    "Rusty",
    "Sandy",
    "Scruffy",
    "Shabby",
    "Shaggy",
    "Shiny",
    "Shy",
    "Silky",
    "Sleepy",
    "Slender",
    "Sly",
    "Smoky",
    "Snug",
    "Sober",
    "Soggy",
    "Solemn",
    "Spry",
    "Steady",
    "Stout",
    "Sturdy",
    "Sunny",
    "Supple",
    "Swampy",
    "Tame",
    "Tangy",
    "Tawny",
    "Tender",
    "Thrifty",
    "Tidy",
    "Timid",
    "Tipsy",
    "Tranquil",
    "Tubby",
    "Twiggy",
    "Urban",
    "Vagrant",
    "Velvet",
    "Vivid",
    "Wary",
    "Wavy",
    "Weary",
    "Wily",
    "Windy",
    "Wintry",
    "Wiry",
    "Witty",
    "Wobbly",
    "Woolly",
    "Zesty",
];

/// Second word of a class name.
const NOUNS: &[&str] = &[
    "Acorn", "Almond", "Anchovy", "Apricot", "Badger", "Barley", "Basil", "Beacon", "Beetle",
    "Biscuit", "Bison", "Bobbin", "Bonnet", "Bramble", "Bucket", "Buckle", "Bunting", "Burrow",
    "Button", "Camel", "Candle", "Canyon", "Carp", "Carrot", "Catkin", "Cedar", "Chipmunk",
    "Cinder", "Clover", "Cobble", "Cockle", "Comet", "Cricket", "Crocus", "Crumpet", "Cuckoo",
    "Daisy", "Dingo", "Dormouse", "Dumpling", "Dunlin", "Egret", "Elk", "Fennel", "Ferret", "Fig",
    "Finch", "Fjord", "Flint", "Gannet", "Garnet", "Gecko", "Gherkin", "Ginger", "Gopher", "Gorse",
    "Granite", "Grebe", "Grouse", "Gull", "Haddock", "Hamlet", "Harbor", "Hazel", "Heather",
    "Hedgehog", "Heron", "Hickory", "Hopper", "Ibex", "Inlet", "Jackal", "Juniper", "Kelp",
    "Kettle", "Kipper", "Kumquat", "Ladle", "Lantern", "Larch", "Lark", "Lemming", "Lentil",
    "Lettuce", "Lichen", "Linnet", "Llama", "Lobster", "Lupin", "Mackerel", "Magpie", "Mallard",
    "Maple", "Marigold", "Marmot", "Marsh", "Meadow", "Minnow", "Mitten", "Mole", "Mongoose",
    "Moorhen", "Moss", "Moth", "Mussel", "Nettle", "Newt", "Noodle", "Nutmeg", "Oak", "Oyster",
    "Paddock", "Parsley", "Parsnip", "Peanut", "Pebble", "Pelican", "Pepper", "Pheasant", "Pickle",
    "Pigeon", "Pine", "Plover", "Plum", "Pocket", "Poppy", "Possum", "Prawn", "Puddle", "Pumpkin",
    "Quail", "Quarry", "Quill", "Quince", "Radish", "Raisin", "Ramble", "Reed", "Rhubarb", "Ridge",
    "Robin", "Rook", "Rowan", "Ruffle", "Saffron", "Sage", "Salmon", "Scone", "Shrimp", "Skylark",
    "Snail", "Spoon", "Starling", "Stoat", "Teacup", "Teapot", "Thicket", "Thimble", "Thistle",
    "Thrush", "Toffee", "Tortoise", "Trout", "Truffle", "Tulip", "Turnip", "Turtle", "Vole",
    "Waffle", "Walnut", "Warbler", "Weasel", "Whistle", "Wicket", "Wigeon", "Willow", "Wombat",
    "Yak", "Yam", "Yarrow", "Zucchini",
];

/// The package under the author's.
const SUB_PACKAGES: &[&str] = &[
    "aim", "aims", "app", "arena", "base", "basic", "battle", "bay", "beta", "black", "blue",
    "bot", "camp", "class", "code", "core", "course", "cove", "dale", "data", "delta", "den",
    "door", "duel", "duels", "dune", "early", "east", "farm", "fen", "field", "fight", "final",
    "fire", "first", "fort", "game", "gamma", "gate", "glen", "gold", "green", "gun", "guns",
    "heath", "hill", "hive", "home", "ice", "keep", "lab", "labs", "lake", "late", "leaf", "lib",
    "lite", "main", "mill", "moon", "moor", "move", "moves", "neo", "nest", "new", "next", "north",
    "old", "omega", "one", "path", "play", "pond", "prime", "pro", "proj", "project", "radar",
    "rain", "red", "river", "road", "robot", "root", "scan", "school", "sea", "second", "simple",
    "sky", "snow", "south", "src", "stable", "star", "stone", "storm", "sun", "surf", "tank",
    "tanks", "tests", "third", "three", "tower", "trail", "tree", "two", "uni", "util", "utils",
    "vale", "wall", "wave", "waves", "west", "white", "wood", "work", "works", "yard",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_lists_have_no_duplicates_or_weight_classes() {
        for list in [ADJECTIVES, NOUNS, SUB_PACKAGES] {
            let mut sorted = list.to_vec();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), list.len());
        }
        for weight in ["mega", "mini", "micro", "nano"] {
            assert!(!SUB_PACKAGES.contains(&weight));
        }
    }

    #[test]
    fn pseudonyms_look_like_robot_names() {
        for seed in [0, 1, -7, 20261220, i64::MIN, i64::MAX] {
            for name in pseudonyms(seed, &["a.A 1", "b.B 1", "c.C 1"]) {
                let (id, version) = name.split_once(' ').expect("a version");
                let parts: Vec<&str> = id.split('.').collect();
                assert_eq!(parts.len(), 3, "{name}");
                assert!((2..=3).contains(&parts[0].len()), "{name}");
                assert!(
                    parts[2].starts_with(|c: char| c.is_ascii_uppercase()),
                    "{name}"
                );
                assert!(
                    version.split('.').all(|n| n.parse::<u32>().is_ok()) && version != "0.0",
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn pseudonyms_depend_only_on_the_seed() {
        let names = ["a.A 1", "b.B 1"];
        assert_eq!(pseudonyms(42, &names), pseudonyms(42, &names));
        assert_ne!(pseudonyms(42, &names), pseudonyms(43, &names));
        let ten = pseudonyms(5, &["x"; 10]);
        let mut unique = ten.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 10);
    }

    /// Fixed so a change of the drawing (which changes battles) can't go unnoticed.
    #[test]
    fn pseudonyms_of_a_known_seed() {
        assert_eq!(
            pseudonyms(42, &["a.A 1", "b.B 1"]),
            ["pcm.aim.FondTrout 0.4", "ba.wood.HazyWalnut 1.9"]
        );
    }
}
