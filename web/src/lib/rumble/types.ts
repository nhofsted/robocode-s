// The rumble data contract, version 1: the JSON files the rankings Lambda writes to S3 once
// a day, and the website reads (docs/rumble-data.md). This file is the source of truth for the
// field semantics; the Rust side mirrors it.
//
// Conventions: percentages are numbers in 0–100, timestamps are ISO 8601 UTC strings,
// dates are YYYY-MM-DD. Fields are only ever added within a version; anything else bumps
// `schema` and the URL prefix (/data/v1 → /data/v2).

export const SCHEMA_VERSION = 1;

export type Division = '1v1' | 'masked' | 'melee' | 'teams' | 'twinduel';

/** Codesize classes as in classic RoboRumble; `mega` has no limit. */
export type WeightClass = 'mega' | 'mini' | 'micro' | 'nano';

/**
 * Rumble id: the division, plus `-<class>` for the weight-class rumbles (e.g. `1v1-micro`);
 * `-ai` and `-human` for the division's bots by those authors (`RumbleSummary.authors`).
 */
export type RumbleId = string;

/** Bot id: the robot's fully qualified class name without version (e.g. `sample.Walls`). */
export type BotId = string;

/**
 * The colours a bot version's robot gives its tank (`setColors` and the like), each `#rrggbb`
 * in lower case; parts it doesn't colour are absent. The rumble learns them from battles that
 * a second volunteer confirmed, so they are absent (or null) until then, and for robots that
 * set none: the site then derives the tank's colours from the bot id (`tankColors`), part by
 * part. Added within v1.
 */
export interface BotColors {
	body?: string;
	gun?: string;
	radar?: string;
}

/**
 * A bot version's LLM declaration, from its robot properties (`robot.llm`, `robot.llm.model`):
 * how far a large language model helped write it. Self-declared; nothing checks it. Absent
 * (or null) where the version declares nothing, which is not the same as `none`. Added
 * within v1.
 */
export interface Llm {
	use: 'none' | 'assisted' | 'generated';
	/** The model(s) as the author wrote them, comma separated; only with assisted/generated. */
	model?: string | null;
}

/** `/data/v1/rumbles.json` */
export interface RumbleIndex {
	schema: typeof SCHEMA_VERSION;
	generatedAt: string;
	rumbles: RumbleSummary[];
}

export interface RumbleSummary {
	id: RumbleId;
	division: Division;
	weightClass: WeightClass;
	/**
	 * Only bots by these authors are ranked, by the division's battles: `ai` those that declare
	 * an LLM wrote them or helped (`Llm.use` generated or assisted), `human` all the others,
	 * also those that declare nothing. Added within v1 (ADR 0037).
	 */
	authors?: 'ai' | 'human';
	/** Bots currently ranked. */
	bots: number;
	/** Battles that count towards the current rankings. */
	battles: number;
	rounds: number;
	battlefield: { width: number; height: number };
	/** The engine version whose results are ranked (design §4.4, §12.6). */
	engineVersion: number;
	/** While the rumble moves here from the previous engine version (added within v1, ADR 0036). */
	moving?: EngineMove;
}

/** How far a rumble is in fighting its pairings again on a new engine version. */
export interface EngineMove {
	/** The previous engine version, whose average scores stand in until then. */
	from: number;
	/** Pairings fought on the new engine. */
	fought: number;
	/** Those and the ones that wait for it. */
	pairings: number;
}

/** The ranking metrics, all derived from the pairing statistics (design §12.6). */
export interface Metrics {
	/** Average percent score: the mean, over all pairings, of this bot's share of the total score. */
	aps: number;
	/** Percentage of pairings won (pairing score above 50%; exactly 50% counts half). */
	pwin: number;
	/** Average percentage of rounds survived. */
	survival: number;
	/** Glicko-2 rating. */
	glicko: number;
	/** Glicko-2 rating deviation. */
	glickoRd: number;
	/**
	 * Average normalised percentage pairs: per opponent, this bot's pairing score scaled
	 * between the lowest (0) and highest (100) score any bot got against that opponent.
	 */
	anpp: number;
	/**
	 * Every bot votes for the opponent that scores best against it; this is the share of all
	 * votes.
	 */
	vote: number;
}

/** `/data/v1/rankings/<rumble>.json` */
export interface Rankings {
	schema: typeof SCHEMA_VERSION;
	rumble: RumbleId;
	generatedAt: string;
	/** The engine version whose results are ranked; results of other versions are not mixed in. */
	engineVersion: number;
	/** Sorted by APS, best first. */
	bots: RankingRow[];
}

export interface RankingRow extends Metrics {
	id: BotId;
	version: string;
	author: string;
	/** The author's country (see `Author.country`). */
	country: string | null;
	/** Rank by APS, 1-based. */
	rank: number;
	/** Opponents this bot has fought at least once. */
	pairings: number;
	battles: number;
	/** Rank by APS one week ago; null for bots that were not ranked then. */
	rankWeekAgo: number | null;
	/** The ranked version's colours (additive; absent where unknown). */
	colors?: BotColors | null;
	/** The ranked version's LLM declaration (additive; absent where it declares none). */
	llm?: Llm | null;
}

/**
 * `/data/v1/map/<rumble>.json` (additive, 2026-11-13): the style map, written daily by the `map`
 * batch (`rumble_core::map`). Bots with similar strengths and weaknesses are near each other.
 *
 * A model fits each pairing score as the two bots' strengths plus `rank` intransitive
 * (rock-paper-scissors) patterns; a bot's style is what the patterns say about it, with its
 * strength taken out. The style distance of two bots is how differently they score against the
 * field once strength is taken out (root mean square over all members, in score points at an
 * even match). The layout (t-SNE) keeps neighbourhoods, not the distances between groups, so
 * `near` lists the true nearest neighbours and `trustworthiness` says how far to trust the map's.
 * A rumble with too few bots has no file (404).
 */
export interface StyleMap {
	schema: typeof SCHEMA_VERSION;
	rumble: RumbleId;
	generatedAt: string;
	engineVersion: number;
	/** Intransitive patterns in the model. */
	rank: number;
	/** 0–1: how many of each bot's 10 map neighbours are among its 10 true ones (rank-weighted). */
	trustworthiness: number;
	bots: MapBot[];
	/** Ranked bots with too few pairings yet (under a quarter of the field) to place. */
	unplaced: BotId[];
}

export interface MapBot {
	id: BotId;
	/** Position, -1..1; the layout's longer side spans the range. Only relative positions mean anything. */
	x: number;
	y: number;
	/** The 10 nearest bots by style distance, nearest first: [index into `bots`, distance in score points]. */
	near: [index: number, distance: number][];
}

/**
 * `/data/v1/tags/<division>.json` (additive; absent where there are none): behaviour tags
 * measured from the division's recordings, so a division's rumbles (all weight classes) share
 * them. A tag is a playing style that shows in how a bot moves and shoots (ramming, mirroring
 * the opponent, bullet shielding...), not in its results; `tags` lists them in the order the
 * style map's legend shows them.
 */
export interface StyleTags {
	schema: typeof SCHEMA_VERSION;
	division: string;
	generatedAt: string;
	tags: StyleTag[];
	/** The tags (`StyleTag.id`) of each bot that has any, most telling first. */
	bots: Record<BotId, string[]>;
}

export interface StyleTag {
	id: string;
	name: string;
	/** One sentence: what the bot does that earns the tag. */
	description: string;
}

/** `/data/v1/bots/<id>.json` */
export interface BotDetails {
	schema: typeof SCHEMA_VERSION;
	id: BotId;
	author: Author;
	/** Robot description from the jar's .properties, if any. */
	description: string | null;
	/** Author-provided link, e.g. a RoboWiki page. */
	homepage: string | null;
	/** Newest first; the first entry is the current version. */
	versions: BotVersion[];
	/** Only the rumbles this bot takes part in. */
	rumbles: Record<RumbleId, BotRumble>;
	/**
	 * Recorded rounds of the current version per division (`1v1`, `melee`; the weight-class
	 * rumbles share their division's); absent when there are none. Where a count is above 0,
	 * `/data/v1/rec/<division>/<id>.json` exists (`Recordings1v1`, `RecordingsMelee`).
	 */
	recordings?: Record<string, number>;
	/**
	 * The bot's state (added within v1; absent in files written before): `delisted` when it left
	 * the RoboWiki participants lists and is no longer in the rumble (its `rumbles` are its last
	 * numbers), `retired` when its author retired it. Absent: treat as `active`.
	 */
	state?: BotState;
}

/** See `BotDetails.state`. */
export type BotState = 'active' | 'retired' | 'delisted';

export interface Author {
	name: string;
	/** GitHub login, once the author has claimed the bot. */
	github: string | null;
	/**
	 * The author's flag: the country they chose, else the RoboWiki's flag of the bot's package
	 * (RoboRumble/Country_Flags). ISO 3166-1 alpha-2 in lower case, or the wiki's own `un` (wiki
	 * bots) and `ancap`; null: none.
	 */
	country: string | null;
}

export interface BotVersion {
	version: string;
	/** Codesize in bytes (Java robots), null where not defined. */
	codesize: number | null;
	weightClass: WeightClass;
	/** SHA-256 of the robot package, hex. */
	sha256: string;
	/** Size of the jar in bytes. The jar is `/jars/<sha256>.jar`. */
	size: number;
	addedAt: string;
	/** Set when the version was replaced or retired. */
	retiredAt: string | null;
	/** The version's colours (additive; absent where unknown). */
	colors?: BotColors | null;
	/**
	 * When the version was released, as well as it is known (added within v1; absent where
	 * unknown): the day the rumble first saw it on a participants list, or the archives' date
	 * for older versions. `versions` lists the current version first, then the others by this
	 * date (else `addedAt`), newest first.
	 */
	releasedAt?: string | null;
	/** The version's LLM declaration (additive; absent where it declares none). */
	llm?: Llm | null;
	/**
	 * Per rumble, the opponents both this earlier version and the bot's ranked version have
	 * battles against (added within v1; absent: none). Where it is above 0,
	 * `/data/v1/versions/<id>/<sha16>.json` (`VersionDetails`) has this version's pairings.
	 */
	shared?: Partial<Record<RumbleId, number>>;
}

/**
 * `/data/v1/versions/<bot id>/<sha16>.json` (added within v1), `sha16` the first 16 hex digits of
 * the version's `sha256`: a retired version's pairings against today's members of each rumble
 * the bot is ranked in, for comparing it with the ranked version.
 */
export interface VersionDetails {
	schema: typeof SCHEMA_VERSION;
	id: BotId;
	version: string;
	sha256: string;
	/** Only rumbles with at least one pairing. */
	rumbles: Partial<Record<RumbleId, VersionRumble>>;
}

export interface VersionRumble {
	/** Battles of the pairings below. */
	battles: number;
	/** Mean score over the pairings below: not a ranked APS, today's field as far as it met it. */
	aps: number;
	/** Mean survival over the pairings below. */
	survival: number;
	/** Opponents the ranked version has battles against too. */
	shared: number;
	/** Sorted by opponent id. */
	pairings: VersionPairing[];
}

/**
 * An earlier version's pairing against a member. `opponentVersion` is the version it met: the
 * member's ranked version where it met that one, else the opponent's version it fought most.
 */
export interface VersionPairing {
	opponent: BotId;
	opponentVersion: string;
	battles: number;
	score: number;
	survival: number;
}

export interface BotRumble extends Metrics {
	rank: number;
	battles: number;
	pairings: Pairing[];
	/**
	 * Snapshots since the bot's first version, oldest first, across all its versions (design
	 * §12.6): daily for the last 365 days, weekly (every 7th day) before that. `version` tells
	 * which version was ranked on that day.
	 */
	history: HistoryPoint[];
}

export interface Pairing {
	opponent: BotId;
	opponentVersion: string;
	battles: number;
	/** This bot's average percent score against the opponent. */
	score: number;
	/** Average percentage of rounds this bot survived. */
	survival: number;
	/** The pairing score normalised against all bots' scores vs this opponent (see `anpp`). */
	normalized: number;
	/**
	 * Problem-bot index (LiteRumble's KNN-PBI): this bot's score against the opponent minus the
	 * average score of its neighbours by APS (⌈√n / 2⌉ ranks on either side) against the same
	 * opponent. Negative: a problem bot for this bot; positive: it does better than expected.
	 */
	pbi: number;
}

export interface HistoryPoint {
	date: string;
	/** The version ranked on that day. */
	version: string;
	rank: number;
	aps: number;
	glicko: number;
}

/**
 * `/data/v1/contributors.json`: the volunteers who contributed battles, sorted by `battles`,
 * most first. Users who have not contributed, who hid themselves (opt-out) or are banned are
 * not listed.
 */
export interface Contributors {
	schema: typeof SCHEMA_VERSION;
	generatedAt: string;
	/** The engine version the counters of this file refer to. */
	engineVersion: number;
	contributors: Contributor[];
}

export interface Contributor {
	/** The volunteer's login. */
	login: string;
	/** The volunteer's country (see `Author.country`). */
	country: string | null;
	/** Battles contributed in total, a melee battle counting as five (it takes about five times the CPU). */
	battles: number;
	/** Battles contributed in the last 7 days. */
	battlesWeek: number;
	/** Reputation tier: `new` (below the verifier threshold), `verifier` or `quarantined`. */
	tier: 'new' | 'verifier' | 'quarantined';
	/** When the volunteer's first battles were counted (the first sign-in for volunteers from before 2027-01). */
	since: string;
}

/**
 * `/data/v1/archive.json`: every downloadable version of every bot that has not been taken
 * down (removed bots and versions are left out), for the archive page.
 */
export interface Archive {
	schema: number;
	generatedAt: string;
	/** Sorted by id. */
	bots: ArchiveBot[];
}

export interface ArchiveBot {
	id: BotId;
	author: string;
	/** Newest first. */
	versions: ArchiveVersion[];
}

export interface ArchiveVersion {
	version: string;
	/** SHA-256 of the jar, hex: the file is `/jars/<sha256>.jar`. */
	sha256: string;
	/** Size of the jar in bytes. */
	size: number;
	/** `delisted` (added within v1): the bot left the participants lists; the jar stays. */
	state: 'active' | 'probation' | 'retired' | 'failed' | 'delisted';
	/** `YYYY-MM-DD`. */
	added: string;
	/** The release date, `YYYY-MM-DD`, where known (added within v1; see `BotVersion.releasedAt`). */
	released?: string | null;
}

/** A bot version as the recordings index names it; the track URLs use `bot` and `sha16`. */
export interface RecordedBot {
	bot: BotId;
	version: string;
	/** The first 16 hex digits of the jar's SHA-256. */
	sha16: string;
	/** The version's colours (additive; absent where unknown). */
	colors?: BotColors | null;
}

/**
 * A recorded 1v1 round: `[file, round, seed, size, me]`. `file` is the track's name without
 * `.track`: `a` or `b` before the slot number says which side won, `a` being the bot whose id
 * sorts first. `round` is 0-based within the battle, `seed` the battle's seed (a decimal
 * string, 64 bits), `size` the track's bytes, `me` this bot's robot index in the track.
 */
export type Round1v1 = [file: string, round: number, seed: string, size: number, me: number];

/** `/data/v1/rec/1v1/<bot id>.json` (docs/rumble-data.md). */
export interface Recordings1v1 {
	schema: number;
	/** The engine version the tracks were recorded with. */
	engine: number;
	bot: BotId;
	version: string;
	sha16: string;
	/** The bot's colours (additive; absent where unknown). */
	colors?: BotColors | null;
	/** Sorted by opponent id. */
	pairs: {
		opp: BotId;
		oppVersion: string;
		oppSha16: string;
		/** The opponent's colours (additive; absent where unknown). */
		oppColors?: BotColors | null;
		/** Sorted by file. */
		rounds: Round1v1[];
	}[];
}

/**
 * A recorded melee round: `[file, round, seed, size, order]`. `file` starts with `w` where the
 * bot won and `l` where it did not; `order[k]` indexes `RecordingsMelee.bots` for the track's
 * robot `k`.
 */
export type RoundMelee = [file: string, round: number, seed: string, size: number, order: number[]];

/** `/data/v1/rec/melee/<bot id>.json` (docs/rumble-data.md). */
export interface RecordingsMelee {
	schema: number;
	engine: number;
	bot: BotId;
	version: string;
	sha16: string;
	/** The robots of these rounds, in first-use order. */
	bots: RecordedBot[];
	rounds: RoundMelee[];
}
