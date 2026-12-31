// Synthetic rumble data in the v1 contract (types.ts), for developing the website before the
// rankings Lambda exists. Seeded, so the same seed always gives the same data. Served at
// /data/v1 by the dev and preview servers (vite.config.ts); never part of a build.
//
// Model: each bot has a skill and a "style" angle; the pairing score of A against B is a
// logistic function of the skill difference plus a non-transitive style term, so rankings
// look plausible and pairing tables have upsets.

import {
	SCHEMA_VERSION,
	type Archive,
	type BotDetails,
	type BotColors,
	type Llm,
	type BotId,
	type BotRumble,
	type BotVersion,
	type Contributor,
	type Contributors,
	type Division,
	type StyleMap,
	type HistoryPoint,
	type Metrics,
	type Pairing,
	type RecordedBot,
	type Recordings1v1,
	type RecordingsMelee,
	type Round1v1,
	type RoundMelee,
	type RankingRow,
	type Rankings,
	type RumbleId,
	type RumbleIndex,
	type RumbleSummary,
	type VersionDetails,
	type VersionPairing,
	type WeightClass
} from './types.ts';

export interface FixtureOptions {
	seed?: number;
	/** The "current" time of the data set. */
	now?: Date;
	/** Size of the 1v1 division; the other divisions scale with it. */
	bots?: number;
}

/** The fixture data set, addressed by path relative to /data/v1 (e.g. `rankings/1v1.json`). */
export interface Fixtures {
	get(path: string): unknown | undefined;
	index(): RumbleIndex;
	rankings(rumble: RumbleId): Rankings | undefined;
	bot(id: BotId): BotDetails | undefined;
	contributors(): Contributors;
	archive(): Archive;
	/** The recordings index of a bot's current version, undefined where it has no rounds. */
	recordings(division: '1v1', id: BotId): Recordings1v1 | undefined;
	recordings(division: 'melee', id: BotId): RecordingsMelee | undefined;
	styleMap(rumble: RumbleId): StyleMap | undefined;
}

interface Bot {
	id: BotId;
	author: string;
	country: string | null;
	skill: number;
	style: number;
	versions: BotVersion[];
	weightClass: WeightClass;
	divisions: Division[];
	/** Fraction of possible opponents fought; below 1 for bots that are still new. */
	coverage: number;
	addedDay: number;
}

interface RumbleState {
	summary: RumbleSummary;
	members: Bot[];
	rows: RankingRow[];
	details: Map<BotId, BotRumble>;
}

/** The engine version the fixtures pretend to rank. */
const ENGINE_VERSION = 1;

const DIVISIONS: { division: Division; classes: WeightClass[]; rounds: number; field: number }[] = [
	{ division: '1v1', classes: ['mega', 'mini', 'micro', 'nano'], rounds: 35, field: 800 },
	{ division: 'melee', classes: ['mega', 'mini', 'micro', 'nano'], rounds: 35, field: 1000 },
	{ division: 'teams', classes: ['mega'], rounds: 10, field: 1200 },
	{ division: 'twinduel', classes: ['mega'], rounds: 75, field: 800 },
	// Last, so the other rumbles' random numbers stay as they were.
	{ division: 'masked', classes: ['mega', 'mini', 'micro', 'nano'], rounds: 35, field: 800 }
];

/** The division whose bots a division ranks: Masked ranks 1v1's (rumble-backend.md §3). */
const roster = (d: Division): Division => (d === 'masked' ? '1v1' : d);

/** Bots up to this rank get recordings, as the backend's slots do (rumble-backend.md §12.5). */
const RECORDED_TOP = 50;
/** Robots in a synthetic melee round: the melee8.track fixture has eight. */
const MELEE_ROBOTS = 8;

const CLASS_ORDER: WeightClass[] = ['nano', 'micro', 'mini', 'mega'];

/** Codesize limits as in classic RoboRumble (exclusive upper bounds). */
const CLASS_LIMIT: Record<WeightClass, number> = {
	nano: 250,
	micro: 750,
	mini: 1500,
	mega: Infinity
};

/** Daily history points this far back; weekly before that. */
const DAILY_DAYS = 365;

const SAMPLES = [
	'sample.Corners',
	'sample.Crazy',
	'sample.Fire',
	'sample.RamFire',
	'sample.SpinBot',
	'sample.Tracker',
	'sample.TrackFire',
	'sample.Walls',
	'sample.VelociRobot',
	'sampleex.Alien'
];

const PREFIXES = ['ax', 'bk', 'cz', 'dv', 'eo', 'fj', 'gm', 'hq', 'ir', 'jt', 'kw', 'lx', 'mn', 'ny', 'op', 'pr', 'qs', 'rt', 'su', 'tv', 'uw', 'vx', 'wy', 'xz', 'yb', 'zc'];
const PACKAGE_WORDS = ['mega', 'mini', 'micro', 'nano', 'bots', 'tank', 'rumble', 'arena', 'lab', 'core', 'zone', 'kit'];
const NAME_FIRST = ['Iron', 'Silent', 'Crimson', 'Rapid', 'Lunar', 'Neon', 'Ghost', 'Thunder', 'Quantum', 'Shadow', 'Pixel', 'Wobbly', 'Static', 'Hollow', 'Brass', 'Frost', 'Cobalt', 'Feral', 'Lucky', 'Glass', 'Sly', 'Red', 'Grey', 'Tiny'];
const NAME_SECOND = ['Viper', 'Comet', 'Tortoise', 'Mirage', 'Hornet', 'Bastion', 'Specter', 'Lancer', 'Gecko', 'Raven', 'Golem', 'Wisp', 'Falcon', 'Badger', 'Kestrel', 'Puma', 'Orbit', 'Sentry', 'Drifter', 'Moth', 'Pike', 'Yeti', 'Beetle', 'Nomad'];
const TEAM_SUFFIX = ['Team', 'Squad', 'Pack', 'Crew'];
const AUTHOR_FIRST = ['quiet', 'rusty', 'pixel', 'bit', 'lazy', 'neon', 'arc', 'orbit', 'tiny', 'grumpy', 'swift', 'night'];
/** Authors' countries, weighted roughly like a programming community; '' is no flag. */
const COUNTRIES = ['us', 'us', 'us', 'br', 'br', 'de', 'de', 'nl', 'be', 'gb', 'gb', 'fr', 'pl', 'cz', 'fi', 'se', 'ca', 'au', 'nz', 'jp', 'cn', 'kr', 'in', 'ru', 'ua', 'es', 'it', 'pt', 'ar', 'za', 'un', 'ancap', '', '', ''];
const AUTHOR_SECOND = ['coder', 'gunner', 'wave', 'tank', 'robo', 'owl', 'fox', 'shark', 'surfer', 'smith'];

export function createFixtures(options: FixtureOptions = {}): Fixtures {
	const seed = options.seed ?? 1;
	const now = options.now ?? new Date('2026-10-11T06:00:00Z');
	const size = options.bots ?? 600;
	const rand = mulberry32(seed);
	const bots = createBots(rand, size, now);
	const byId = new Map(bots.map((b) => [b.id, b]));

	const rumbles = new Map<RumbleId, RumbleState>();
	for (const d of DIVISIONS) {
		for (const weightClass of d.classes) {
			const id = weightClass === 'mega' ? d.division : `${d.division}-${weightClass}`;
			const members = bots.filter(
				(b) => b.divisions.includes(roster(d.division)) && fitsClass(b.weightClass, weightClass)
			);
			rumbles.set(id, buildRumble(id, d.division, weightClass, d, members, seed, now));
		}
		// AI: the division's bots that declare an LLM wrote them or helped; Human: the others.
		if (d.classes.length === 1) continue;
		for (const authors of ['ai', 'human'] as const) {
			const id = `${d.division}-${authors}`;
			const members = rumbles
				.get(d.division)!
				.members.filter((b) => ['assisted', 'generated'].includes(b.versions[0].llm?.use ?? '') === (authors === 'ai'));
			const state = buildRumble(id, d.division, 'mega', d, members, seed, now);
			state.summary.authors = authors;
			rumbles.set(id, state);
		}
	}

	const generatedAt = now.toISOString();

	const index = (): RumbleIndex => ({
		schema: SCHEMA_VERSION,
		generatedAt,
		rumbles: [...rumbles.values()].map((r) => r.summary)
	});

	const rankings = (rumble: RumbleId): Rankings | undefined => {
		const r = rumbles.get(rumble);
		if (!r) return undefined;
		return {
			schema: SCHEMA_VERSION,
			rumble,
			generatedAt,
			engineVersion: ENGINE_VERSION,
			bots: r.rows
		};
	};

	// Most bots' newest retired version has a version file: about four in five of today's
	// opponents, scores near today's (a little worse on average), a few opponents met in their
	// previous version.
	function versionFile(id: BotId, sha16: string): VersionDetails | undefined {
		const b = byId.get(id);
		const v = b?.versions[1];
		if (!b || !v || v.sha256.slice(0, 16) !== sha16 || hash(`vf:${id}`) % 5 === 0) return undefined;
		const clamp = (x: number) => Math.round(Math.min(99, Math.max(1, x)) * 100) / 100;
		const out: VersionDetails['rumbles'] = {};
		for (const [rid, r] of rumbles) {
			const d = r.details.get(id);
			if (!d) continue;
			const pairings: VersionPairing[] = d.pairings
				.filter((p) => hash(`vf:${id}|${p.opponent}`) % 5 !== 0)
				.map((p) => {
					const h = hash(`vf:${id}|${rid}|${p.opponent}`);
					const opp = byId.get(p.opponent);
					const older = h % 9 === 0 && opp !== undefined && opp.versions.length > 1;
					const delta = ((h % 1000) / 1000 - 0.6) * 12;
					return {
						opponent: p.opponent,
						opponentVersion: older ? opp.versions[1].version : p.opponentVersion,
						battles: 1 + (h % 20),
						score: clamp(p.score + delta),
						survival: clamp(p.survival + delta * 1.3)
					};
				})
				.sort((x, y) => (x.opponent < y.opponent ? -1 : 1));
			if (pairings.length === 0) continue;
			const mean = (f: (p: VersionPairing) => number) =>
				Math.round((pairings.reduce((t, p) => t + f(p), 0) / pairings.length) * 100) / 100;
			out[rid] = {
				battles: pairings.reduce((t, p) => t + p.battles, 0),
				aps: mean((p) => p.score),
				survival: mean((p) => p.survival),
				shared: pairings.length,
				pairings
			};
		}
		if (Object.keys(out).length === 0) return undefined;
		return { schema: SCHEMA_VERSION, id, version: v.version, sha256: v.sha256, rumbles: out };
	}

	const bot = (id: BotId): BotDetails | undefined => {
		const b = byId.get(id);
		if (!b) return undefined;
		const previous = b.versions[1] ? versionFile(id, b.versions[1].sha256.slice(0, 16)) : undefined;
		const versions = b.versions.map((v, i) => {
			if (i !== 1 || !previous) return v;
			const shared = Object.fromEntries(
				Object.entries(previous.rumbles).map(([rid, r]) => [rid, r?.shared ?? 0])
			);
			return { ...v, shared };
		});
		const entries: Record<RumbleId, BotRumble> = {};
		for (const [rid, r] of rumbles) {
			const d = r.details.get(id);
			if (d) entries[rid] = d;
		}
		const recorded = {
			'1v1': recordings1v1(id)?.pairs.reduce((n, p) => n + p.rounds.length, 0) ?? 0,
			melee: recordingsMelee(id)?.rounds.length ?? 0
		};
		const counts = Object.fromEntries(Object.entries(recorded).filter(([, n]) => n > 0));
		return {
			schema: SCHEMA_VERSION,
			id,
			author: { name: b.author, github: hash(id) % 3 === 0 ? b.author : null, country: b.country },
			description: hash(id) % 4 === 0 ? null : `${shortName(id)}: a ${b.weightClass} bot.`,
			homepage: hash(id) % 2 === 0 ? `https://robowiki.net/wiki/${shortName(id)}` : null,
			versions,
			rumbles: entries,
			...(Object.keys(counts).length > 0 ? { recordings: counts } : {})
		};
	};

	const recordedBot = (b: Bot): RecordedBot => ({
		bot: b.id,
		version: b.versions[0].version,
		sha16: b.versions[0].sha256.slice(0, 16),
		...colorsOf(b.versions[0])
	});
	const rankIn = (rumble: RumbleId) =>
		new Map(rumbles.get(rumble)?.rows.map((r) => [r.id, r.rank]) ?? []);
	const ranks1v1 = rankIn('1v1');
	const ranksMelee = rankIn('melee');

	// 1v1: a pair that has fought and has a top-50 bot is recorded, with 0 to 6 rounds, decided
	// by the pair alone so that both bots' files agree. The robot order is the pair's too.
	function recordings1v1(id: BotId): Recordings1v1 | undefined {
		const me = byId.get(id);
		const entry = rumbles.get('1v1')?.details.get(id);
		if (!me || !entry) return undefined;
		const pairs: Recordings1v1['pairs'] = [];
		for (const p of entry.pairings) {
			const opp = byId.get(p.opponent);
			if (!opp) continue;
			if ((ranks1v1.get(id) ?? Infinity) > RECORDED_TOP && (ranks1v1.get(opp.id) ?? Infinity) > RECORDED_TOP) continue;
			const [first, second] = id < opp.id ? [id, opp.id] : [opp.id, id];
			const h = hash(`rec:${first}|${second}`);
			const count = h % 7;
			if (count === 0) continue;
			const firstIsMe = first === id;
			const rounds: Round1v1[] = [];
			for (let i = 0; i < count; i++) {
				const hi = hash(`rec:${first}|${second}|${i}`);
				const side = hi % 2 === 0 ? 'a' : 'b';
				// The robot index of the bot that sorts first; the other has the other.
				const firstIndex = (h >>> 3) % 2;
				rounds.push([
					`${side}-${i}`,
					hi % 35,
					String(BigInt.asIntN(64, BigInt(hi) * 2862933555777941757n + BigInt(h))),
					3000 + (hi % 20_000),
					firstIsMe ? firstIndex : 1 - firstIndex
				]);
			}
			rounds.sort((x, y) => (x[0] < y[0] ? -1 : 1));
			const oppColors = opp.versions[0].colors;
			pairs.push({
				opp: opp.id,
				oppVersion: opp.versions[0].version,
				oppSha16: recordedBot(opp).sha16,
				...(oppColors ? { oppColors } : {}),
				rounds
			});
		}
		if (pairs.length === 0) return undefined;
		pairs.sort((x, y) => (x.opp < y.opp ? -1 : 1));
		return { schema: SCHEMA_VERSION, engine: ENGINE_VERSION, ...recordedBot(me), pairs };
	}

	// Melee: top-50 bots have up to 5 rounds each won and not won, in fields of eight bots.
	function recordingsMelee(id: BotId): RecordingsMelee | undefined {
		const me = byId.get(id);
		const members = rumbles.get('melee')?.members;
		if (!me || !members || (ranksMelee.get(id) ?? Infinity) > RECORDED_TOP) return undefined;
		const others = members.filter((m) => m.id !== id);
		const field: RecordedBot[] = [];
		const rounds: RoundMelee[] = [];
		for (const kind of ['w', 'l']) {
			const count = hash(`rec:${id}|${kind}`) % 6;
			for (let i = 0; i < count; i++) {
				const h = hash(`rec:${id}|${kind}|${i}`);
				// Seven opponents picked by stepping through the members; the bot at a random place.
				const fight = [me, ...Array.from({ length: MELEE_ROBOTS - 1 }, (_, k) => others[(h + k * 37) % others.length])];
				const order = fight.map((bot) => {
					let at = field.findIndex((f) => f.bot === bot.id);
					if (at < 0) at = field.push(recordedBot(bot)) - 1;
					return at;
				});
				const shift = h % MELEE_ROBOTS;
				rounds.push([
					`${kind}-${i}`,
					h % 35,
					String(BigInt.asIntN(64, BigInt(h) * 6364136223846793005n)),
					3000 + (h % 30_000),
					[...order.slice(shift), ...order.slice(0, shift)]
				]);
			}
		}
		if (rounds.length === 0) return undefined;
		return { schema: SCHEMA_VERSION, engine: ENGINE_VERSION, ...recordedBot(me), bots: field, rounds };
	}

	const contributors = (): Contributors => createContributors(seed, now);

	// Every bot with all its versions; the newest is active, older ones are retired.
	const archive = (): Archive => ({
		schema: SCHEMA_VERSION,
		generatedAt: now.toISOString(),
		bots: [...bots]
			.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
			.map((b) => ({
				id: b.id,
				author: b.author,
				versions: b.versions.map((v) => ({
					version: v.version,
					sha256: v.sha256,
					size: v.size,
					state: v.retiredAt ? ('retired' as const) : ('active' as const),
					added: v.addedAt.slice(0, 10),
					released: v.releasedAt?.slice(0, 10) ?? null
				}))
			}))
	});

	// A made-up style map: a handful of styles (a bot keeps its style in every rumble), strong
	// bots drifting towards one side as in the real maps, true neighbours by layout distance.
	const styleMap = (rumble: RumbleId): StyleMap | undefined => {
		const r = rumbles.get(rumble);
		if (!r) return undefined;
		const need = Math.ceil((r.rows.length - 1) / 4);
		const placed = r.rows.filter((row) => row.pairings >= need);
		if (placed.length < 20) return undefined;
		const styles = 7;
		const points = placed.map((row) => {
			const h = hash(row.id);
			const rand = mulberry32(h);
			const angle = ((h % styles) / styles) * 2 * Math.PI;
			const strength = (row.aps - 50) / 50;
			const gauss = () => (rand() + rand() + rand() - 1.5) * 0.35;
			return [Math.cos(angle) * 0.6 + gauss() + strength * 0.3, Math.sin(angle) * 0.6 + gauss() - strength * 0.4];
		});
		const xs = points.map((p) => p[0]);
		const ys = points.map((p) => p[1]);
		const half = Math.max(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys)) / 2 || 1;
		const mid = [(Math.max(...xs) + Math.min(...xs)) / 2, (Math.max(...ys) + Math.min(...ys)) / 2];
		const round = (v: number, d: number) => Math.round(v * 10 ** d) / 10 ** d;
		return {
			schema: SCHEMA_VERSION,
			rumble,
			generatedAt,
			engineVersion: ENGINE_VERSION,
			rank: 8,
			trustworthiness: 0.97,
			bots: placed.map((row, i) => ({
				id: row.id,
				x: round((points[i][0] - mid[0]) / half, 4),
				y: round((points[i][1] - mid[1]) / half, 4),
				near: points
					.map((q, j): [number, number] => [j, Math.hypot(q[0] - points[i][0], q[1] - points[i][1])])
					.filter(([j]) => j !== i)
					.sort((a, b) => a[1] - b[1] || a[0] - b[0])
					.slice(0, 10)
					.map(([j, d]): [number, number] => [j, round(2 + d * 12, 2)])
			})),
			unplaced: r.rows.filter((row) => row.pairings < need).map((row) => row.id)
		};
	};

	const get = (path: string): unknown | undefined => {
		const clean = path.replace(/^\/+/, '');
		if (clean === 'rumbles.json') return index();
		if (clean === 'contributors.json') return contributors();
		if (clean === 'archive.json') return archive();
		let m = /^rankings\/([^/]+)\.json$/.exec(clean);
		if (m) return rankings(decodeURIComponent(m[1]));
		m = /^map\/([^/]+)\.json$/.exec(clean);
		if (m) return styleMap(decodeURIComponent(m[1]));
		m = /^bots\/([^/]+)\.json$/.exec(clean);
		if (m) return bot(decodeURIComponent(m[1]));
		m = /^versions\/([^/]+)\/([0-9a-f]{16})\.json$/.exec(clean);
		if (m) return versionFile(decodeURIComponent(m[1]), m[2]);
		m = /^rec\/(1v1|melee)\/([^/]+)\.json$/.exec(clean);
		if (m) {
			const id = decodeURIComponent(m[2]);
			return m[1] === '1v1' ? recordings1v1(id) : recordingsMelee(id);
		}
		return undefined;
	};

	return { get, index, rankings, bot, contributors, archive, styleMap, recordings: ((division: string, id: BotId) => (division === '1v1' ? recordings1v1(id) : recordingsMelee(id))) as Fixtures['recordings'] };
}

const LOGIN_FIRST = ['quiet', 'rusty', 'pixel', 'bit', 'lazy', 'neon', 'arc', 'orbit', 'tiny', 'grumpy', 'swift', 'night', 'cold', 'dusty'];
const LOGIN_SECOND = ['coder', 'farm', 'node', 'box', 'rig', 'lab', 'pi', 'cluster', 'tower', 'laptop', 'vm'];

/** The volunteers list: heavy-tailed battle counts, sorted by battles, most first. */
function createContributors(seed: number, now: Date): Contributors {
	const rand = mulberry32(seed ^ 0x5eed);
	const logins = new Set<string>();
	const list: Contributor[] = [];
	while (list.length < 40) {
		const login = `${pick(rand, LOGIN_FIRST)}-${pick(rand, LOGIN_SECOND)}${rand() < 0.5 ? Math.floor(rand() * 100) : ''}`;
		if (logins.has(login)) continue;
		logins.add(login);
		const battles = Math.max(1, Math.floor(200_000 * rand() ** 4));
		const active = rand() < 0.6;
		const sinceDays = 1 + Math.floor(rand() * 200);
		const verifier = battles > 5000 && rand() < 0.8;
		list.push({
			login,
			country: COUNTRIES[hash(login) % COUNTRIES.length] || null,
			battles,
			battlesWeek: active ? Math.min(battles, Math.floor(battles * (0.02 + rand() * 0.2))) : 0,
			tier: verifier ? 'verifier' : rand() < 0.03 ? 'quarantined' : 'new',
			since: new Date(now.getTime() - sinceDays * 86_400_000).toISOString()
		});
	}
	list.sort((a, b) => b.battles - a.battles || (a.login < b.login ? -1 : 1));
	return {
		schema: SCHEMA_VERSION,
		generatedAt: now.toISOString(),
		engineVersion: ENGINE_VERSION,
		contributors: list
	};
}

function createBots(rand: () => number, size: number, now: Date): Bot[] {
	const used = new Set<string>();
	const bots: Bot[] = [];
	const authors = Array.from({ length: Math.ceil(size / 3) }, (_, i) => {
		const a = pick(rand, AUTHOR_FIRST) + pick(rand, AUTHOR_SECOND);
		return i % 5 === 0 ? a : a + Math.floor(rand() * 100);
	});

	const add = (id: string, author: string, divisions: Division[], codesize: number, strength: number) => {
		if (used.has(id)) return;
		used.add(id);
		const versions = createVersions(rand, id, codesize, now);
		const addedDay = Math.round(daysBetween(new Date(versions[0].addedAt), now));
		bots.push({
			id,
			author,
			country: author === 'Mathew A. Nelson' ? 'us' : COUNTRIES[hash(author) % COUNTRIES.length] || null,
			skill: strength,
			style: rand() * Math.PI * 2,
			versions,
			weightClass: classOf(codesize),
			divisions,
			coverage: addedDay < 3 ? 0.2 + rand() * 0.6 : 1,
			addedDay
		});
	};

	SAMPLES.forEach((id, i) =>
		add(id, 'Mathew A. Nelson', ['1v1', 'melee'], 300 + i * 90, -2.2 + rand() * 0.6)
	);

	while (bots.length < size) {
		const pkg = `${pick(rand, PREFIXES)}${rand() < 0.4 ? '.' + pick(rand, PACKAGE_WORDS) : ''}`;
		const id = `${pkg}.${pick(rand, NAME_FIRST)}${pick(rand, NAME_SECOND)}`;
		const codesize = randomCodesize(rand);
		const divisions: Division[] = ['1v1'];
		if (rand() < 0.35) divisions.push('melee');
		add(id, pick(rand, authors), divisions, codesize, gaussian(rand) + (codesize > 1500 ? 0.4 : 0));
	}

	// Melee-only bots, and team bots (teams are separate robots in classic: a .team file).
	const extra = Math.round(size / 8);
	for (let i = 0; i < extra; i++) {
		const id = `${pick(rand, PREFIXES)}.melee.${pick(rand, NAME_FIRST)}${pick(rand, NAME_SECOND)}`;
		add(id, pick(rand, authors), ['melee'], randomCodesize(rand), gaussian(rand));
	}
	const teams = Math.max(12, Math.round(size / 15));
	for (let i = 0; i < teams; i++) {
		const id = `${pick(rand, PREFIXES)}.${pick(rand, NAME_SECOND)}${pick(rand, TEAM_SUFFIX)}`;
		add(id, pick(rand, authors), rand() < 0.5 ? ['teams', 'twinduel'] : ['teams'], 4000, gaussian(rand));
	}
	return bots;
}

function createVersions(rand: () => number, id: string, codesize: number, now: Date): BotVersion[] {
	const count = 1 + Math.floor(rand() * rand() * 5);
	let major = 1 + Math.floor(rand() * 3);
	let minor = 0;
	const versions: BotVersion[] = [];
	// Oldest first, then reversed. Each version comes a while after the previous one; a few
	// bots have a version that is only days old, so "new" bots and partial pairings show up.
	const fresh = rand() < 0.04;
	let day = count === 1 && fresh ? Math.floor(rand() * 7) : Math.floor(400 + rand() * 2500);
	for (let i = 0; i < count; i++) {
		if (rand() < 0.3) {
			major++;
			minor = 0;
		} else minor++;
		const added = new Date(now.getTime() - day * 86_400_000);
		versions.push({
			version: `${major}.${minor}`,
			codesize: Math.max(60, Math.round(codesize * (0.85 + 0.03 * i))),
			weightClass: classOf(codesize),
			sha256: sha256Like(`${id}@${major}.${minor}`),
			size: jarSize(`${id}@${major}.${minor}`),
			addedAt: added.toISOString(),
			retiredAt: null,
			releasedAt: added.toISOString()
		});
		const last = i === count - 2;
		day = last && fresh ? Math.floor(rand() * 7) : Math.floor(day * (0.25 + 0.5 * rand()));
	}
	for (let i = 0; i < versions.length - 1; i++) versions[i].retiredAt = versions[i + 1].addedAt;
	versions.reverse();
	// A third of the bots have the colours their robot sets (from the id, so the seeded data
	// doesn't move); some colour only the body.
	const h = hash(`colors:${id}`);
	if (h % 3 === 0) versions[0].colors = fixtureColors(h);
	// A few newest versions declare an LLM (robot.llm), now and then a model the site has no
	// logo for, or none named.
	const l = hash(`llm:${id}`) % 48;
	if (l < LLM_FIXTURES.length) versions[0].llm = LLM_FIXTURES[l];
	return versions;
}

const LLM_FIXTURES: Llm[] = [
	{ use: 'generated', model: 'Claude Opus 4.5' },
	{ use: 'assisted', model: 'GPT-5' },
	{ use: 'assisted', model: 'Gemini 2.5 Pro, Claude Sonnet 4.5' },
	{ use: 'generated', model: 'DeepSeek V3' },
	{ use: 'assisted', model: 'Grok 4' },
	{ use: 'generated', model: 'Falcon 180B' },
	{ use: 'assisted' },
	{ use: 'none' }
];

function fixtureColors(h: number): BotColors {
	const hex = (n: number) => '#' + (n & 0xffffff).toString(16).padStart(6, '0');
	const body = hex(Math.imul(h, 2654435761));
	return h % 4 === 0 ? { body } : { body, gun: hex(Math.imul(h, 40503)), radar: hex(Math.imul(h, 69069)) };
}

/** `{ colors }` where the version has colours, to spread into data that carries them. */
function colorsOf(v: BotVersion): { colors?: BotColors } {
	return v.colors ? { colors: v.colors } : {};
}

/** `{ llm }` where the version declares one. */
function llmOf(v: BotVersion): { llm?: Llm } {
	return v.llm ? { llm: v.llm } : {};
}

function buildRumble(
	id: RumbleId,
	division: Division,
	weightClass: WeightClass,
	d: (typeof DIVISIONS)[number],
	members: Bot[],
	seed: number,
	now: Date
): RumbleState {
	const n = members.length;
	const rand = mulberry32(seed ^ hash(id));
	// score[i][j]: bot i's percent score against bot j (NaN if they never fought).
	const score: Float64Array[] = members.map(() => new Float64Array(n).fill(NaN));
	const survival: Float64Array[] = members.map(() => new Float64Array(n).fill(NaN));
	const battles: Int32Array[] = members.map(() => new Int32Array(n));
	const spread = division === '1v1' ? 0.75 : 0.5;

	for (let i = 0; i < n; i++) {
		for (let j = i + 1; j < n; j++) {
			const a = members[i];
			const b = members[j];
			if (rand() > Math.min(a.coverage, b.coverage)) continue;
			const x =
				spread * (a.skill - b.skill) + 0.45 * Math.sin(a.style - b.style) + 0.15 * gaussian(rand);
			const s = 100 / (1 + Math.exp(-x));
			const surv = clamp(50 + (s - 50) * 1.3 + 4 * gaussian(rand), 0, 100);
			const count = 1 + Math.floor(rand() * 6);
			score[i][j] = s;
			score[j][i] = 100 - s;
			survival[i][j] = surv;
			survival[j][i] = 100 - surv;
			battles[i][j] = battles[j][i] = count;
		}
	}

	// Per-opponent min and max, for the normalised score (ANPP), and the best scorer (vote).
	const minVs = new Float64Array(n).fill(Infinity);
	const maxVs = new Float64Array(n).fill(-Infinity);
	const votes = new Float64Array(n);
	for (let j = 0; j < n; j++) {
		let best = -1;
		for (let i = 0; i < n; i++) {
			const s = score[i][j];
			if (Number.isNaN(s)) continue;
			if (s < minVs[j]) minVs[j] = s;
			if (s > maxVs[j]) {
				maxVs[j] = s;
				best = i;
			}
		}
		if (best >= 0) votes[best]++;
	}

	const metrics: (Metrics & { battles: number; pairings: number })[] = members.map((bot, i) => {
		let sum = 0;
		let wins = 0;
		let surv = 0;
		let norm = 0;
		let pairings = 0;
		let total = 0;
		for (let j = 0; j < n; j++) {
			const s = score[i][j];
			if (Number.isNaN(s)) continue;
			pairings++;
			total += battles[i][j];
			sum += s;
			surv += survival[i][j];
			wins += s > 50 ? 1 : s === 50 ? 0.5 : 0;
			norm += maxVs[j] > minVs[j] ? (100 * (s - minVs[j])) / (maxVs[j] - minVs[j]) : 50;
		}
		const aps = pairings ? sum / pairings : 50;
		return {
			aps,
			pwin: pairings ? (100 * wins) / pairings : 0,
			survival: pairings ? surv / pairings : 0,
			glicko: 1500 + (aps - 50) * 14 + 6 * gaussian(rand),
			glickoRd: 18 + 60 / Math.sqrt(1 + total / 40),
			anpp: pairings ? norm / pairings : 50,
			vote: (100 * votes[i]) / n,
			battles: total,
			pairings
		};
	});

	const order = members.map((_, i) => i).sort((x, y) => metrics[y].aps - metrics[x].aps);
	const rankOf = new Int32Array(n);
	order.forEach((i, r) => (rankOf[i] = r + 1));

	// KNN-PBI: score minus the average score of the neighbours by APS against the same opponent.
	const halfK = Math.ceil(Math.sqrt(n) / 2);
	const pbi = (i: number, j: number): number => {
		const r = rankOf[i] - 1;
		let sum = 0;
		let count = 0;
		for (let q = Math.max(0, r - halfK); q <= Math.min(n - 1, r + halfK); q++) {
			const nb = order[q];
			if (nb === i || Number.isNaN(score[nb][j])) continue;
			sum += score[nb][j];
			count++;
		}
		return count ? score[i][j] - sum / count : 0;
	};

	const details = new Map<BotId, BotRumble>();
	const rows: RankingRow[] = order.map((i) => {
		const bot = members[i];
		const m = metrics[i];
		const history = createHistory(rand, bot, rankOf[i], m, n, now);
		const weekAgo = history.length > 7 ? history[history.length - 8].rank : null;
		const pairings: Pairing[] = [];
		for (let j = 0; j < n; j++) {
			const s = score[i][j];
			if (Number.isNaN(s)) continue;
			pairings.push({
				opponent: members[j].id,
				opponentVersion: members[j].versions[0].version,
				battles: battles[i][j],
				score: round(s, 2),
				survival: round(survival[i][j], 2),
				normalized: round(
					maxVs[j] > minVs[j] ? (100 * (s - minVs[j])) / (maxVs[j] - minVs[j]) : 50,
					2
				),
				pbi: round(pbi(i, j), 2)
			});
		}
		const rounded = roundMetrics(m);
		details.set(bot.id, { ...rounded, rank: rankOf[i], battles: m.battles, pairings, history });
		return {
			id: bot.id,
			version: bot.versions[0].version,
			author: bot.author,
			country: bot.country,
			rank: rankOf[i],
			...rounded,
			pairings: m.pairings,
			battles: m.battles,
			rankWeekAgo: weekAgo,
			...colorsOf(bot.versions[0]),
			...llmOf(bot.versions[0])
		};
	});

	return {
		summary: {
			id,
			division,
			weightClass,
			bots: n,
			battles: Math.round(metrics.reduce((t, m) => t + m.battles, 0) / 2),
			rounds: d.rounds,
			battlefield: { width: d.field, height: d.field === 800 ? 600 : d.field },
			engineVersion: ENGINE_VERSION
		},
		members,
		rows,
		details
	};
}

/**
 * A random walk backwards from today's values, across the bot's versions: at each release the
 * scores step (older versions were usually weaker) and settle from noisy early estimates.
 */
function createHistory(
	rand: () => number,
	bot: Bot,
	rank: number,
	m: Metrics,
	n: number,
	now: Date
): HistoryPoint[] {
	const days = Math.round(daysBetween(new Date(bot.versions.at(-1)!.addedAt), now)) + 1;
	const points: HistoryPoint[] = [];
	let r = rank;
	let aps = m.aps;
	let glicko = m.glicko;
	let v = 0;
	for (let k = 0; k < days; k += k < DAILY_DAYS ? 1 : 7) {
		const date = isoDay(now, -k);
		// Step back to the version that was current on this day.
		while (v < bot.versions.length - 1 && date < bot.versions[v].addedAt.slice(0, 10)) {
			v++;
			const step = 0.5 + rand() * 3.5;
			aps = clamp(aps - step, 0, 100);
			glicko -= step * 14;
			r = clamp(r + step * Math.max(1, n / 60), 1, n);
		}
		points.push({
			date,
			version: bot.versions[v].version,
			rank: Math.round(r),
			aps: round(aps, 2),
			glicko: round(glicko, 1)
		});
		const age = Math.round(daysBetween(new Date(bot.versions[v].addedAt), now)) - k;
		const jitter = (age < 10 ? 1.5 : 0.25) * (k < DAILY_DAYS ? 1 : 2.6);
		aps = clamp(aps + jitter * gaussian(rand) * 0.4, 0, 100);
		r = clamp(r + jitter * gaussian(rand) * Math.max(1, n / 200), 1, n);
		glicko += jitter * gaussian(rand) * 4;
	}
	return points.reverse();
}

function roundMetrics(m: Metrics): Metrics {
	return {
		aps: round(m.aps, 2),
		pwin: round(m.pwin, 2),
		survival: round(m.survival, 2),
		glicko: round(m.glicko, 1),
		glickoRd: round(m.glickoRd, 1),
		anpp: round(m.anpp, 2),
		vote: round(m.vote, 2)
	};
}

export function classOf(codesize: number): WeightClass {
	return CLASS_ORDER.find((c) => codesize < CLASS_LIMIT[c]) ?? 'mega';
}

function fitsClass(bot: WeightClass, rumble: WeightClass): boolean {
	return CLASS_ORDER.indexOf(bot) <= CLASS_ORDER.indexOf(rumble);
}

function randomCodesize(rand: () => number): number {
	const r = rand();
	if (r < 0.12) return 80 + Math.floor(rand() * 169);
	if (r < 0.3) return 250 + Math.floor(rand() * 499);
	if (r < 0.5) return 750 + Math.floor(rand() * 749);
	return 1500 + Math.floor(rand() * 9000);
}

function shortName(id: BotId): string {
	return id.slice(id.lastIndexOf('.') + 1);
}

function isoDay(now: Date, offset: number): string {
	return new Date(now.getTime() + offset * 86_400_000).toISOString().slice(0, 10);
}

function daysBetween(a: Date, b: Date): number {
	return (b.getTime() - a.getTime()) / 86_400_000;
}

/** A plausible jar size: 8 to 200 KB. */
function jarSize(text: string): number {
	return 8_000 + (hash(`size:${text}`) % 192_000);
}

function sha256Like(text: string): string {
	let out = '';
	let h = hash(text);
	for (let i = 0; i < 8; i++) {
		h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d) >>> 0;
		out += h.toString(16).padStart(8, '0');
	}
	return out;
}

function hash(text: string): number {
	let h = 2166136261;
	for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
	return h >>> 0;
}

function mulberry32(seed: number): () => number {
	let a = seed >>> 0;
	return () => {
		a = (a + 0x6d2b79f5) >>> 0;
		let t = a;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

function gaussian(rand: () => number): number {
	const u = 1 - rand();
	return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * rand());
}

function pick<T>(rand: () => number, items: readonly T[]): T {
	return items[Math.floor(rand() * items.length)];
}

function clamp(x: number, lo: number, hi: number): number {
	return Math.min(hi, Math.max(lo, x));
}

function round(x: number, digits: number): number {
	const f = 10 ** digits;
	return Math.round(x * f) / f;
}
