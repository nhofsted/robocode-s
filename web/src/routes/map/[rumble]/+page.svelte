<script lang="ts">
	// The style map of a rumble (types.ts `StyleMap`). Reached from a bot's page (`?bot=<id>`
	// selects it), not from the navigation: it is a curiosity, not a ranking.
	import { resolve } from '$app/paths';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import SampleNotice from '#lib/components/SampleNotice.svelte';
	import StyleMapChart from '#lib/components/StyleMapChart.svelte';
	import { className, formatCount, formatDate, formatNumber, rumbleName, shortName } from '#lib/rumble/format.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	/** Bots a map needs (`MIN_BOTS` in rumble-core's map.rs). */
	const MIN_BOTS = 20;

	const title = $derived(rumbleName(data.summary));
	const rumble = $derived(data.summary.id);
	const bots = $derived(data.map?.bots ?? []);
	const indexOf = $derived(new Map(bots.map((b, i) => [b.id, i])));
	const info = $derived(new Map(data.rankings.bots.map((r) => [r.id, { rank: r.rank, aps: r.aps }])));

	const wanted = $derived(page.url.searchParams.get('bot'));
	let picked: number | null | undefined = $state(undefined);
	// The URL's bot until the visitor picks another (or none).
	const selected = $derived(picked !== undefined ? picked : wanted !== null ? (indexOf.get(wanted) ?? null) : null);
	const unplacedWanted = $derived(wanted !== null && !indexOf.has(wanted) && data.map?.unplaced.includes(wanted));

	function select(index: number | null) {
		picked = index;
		const url = new URL(page.url.href);
		if (index === null) url.searchParams.delete('bot');
		else url.searchParams.set('bot', bots[index].id);
		replaceState(url, {});
	}

	let search = $state('');
	/** The bot the search names: its full id, or else the one bot whose id or short name matches (any case). */
	function lookup(text: string): number | undefined {
		const exact = indexOf.get(text);
		if (exact !== undefined || text === '') return exact;
		const lower = text.toLowerCase();
		const hits = bots.flatMap((b, i) =>
			b.id.toLowerCase() === lower || shortName(b.id).toLowerCase() === lower ? [i] : []
		);
		return hits.length === 1 ? hits[0] : undefined;
	}
	function show(i: number | undefined) {
		if (i === undefined) return;
		select(i);
		search = '';
	}
	function find(event: SubmitEvent) {
		event.preventDefault();
		show(lookup(search.trim()));
	}
	// Picking from the suggestions fills in a full id: show that bot straight away, no Enter needed.
	function oninput(event: Event & { currentTarget: HTMLInputElement }) {
		show(indexOf.get(event.currentTarget.value.trim()));
	}

	// Colour by behaviour tags (types.ts `StyleTags`), where the division has them.
	// Distinct on the dark panel, the first ones the most distinct.
	const PALETTE = ['#ff6b4a', '#2ec4b6', '#ffd23f', '#ff8fc8', '#5ab0ff', '#9ad94a', '#c38bff', '#e9c9a0', '#4dd0e1', '#f78c2e', '#b8c4a0', '#f2f2f2', '#d4145a', '#1f9e89', '#a67c52', '#7b8cff', '#d65cff', '#7a9a2e', '#00a0ff', '#c0603a'];
	// `?colour=tags` until the visitor picks; the URL follows the pick, so the view can be shared.
	let pickedColour: 'aps' | 'tags' | undefined = $state(undefined);
	const colourBy = $derived(pickedColour ?? (page.url.searchParams.get('colour') === 'tags' ? 'tags' : 'aps'));
	function setColour(colour: 'aps' | 'tags') {
		pickedColour = colour;
		const url = new URL(page.url.href);
		if (colour === 'tags') url.searchParams.set('colour', 'tags');
		else url.searchParams.delete('colour');
		replaceState(url, {});
	}
	let hiddenTags: string[] = $state([]);
	const tagDefs = $derived(data.tags?.tags ?? []);
	const tagDef = $derived(new Map(tagDefs.map((t, k) => [t.id, { ...t, color: PALETTE[k % PALETTE.length] }])));
	const tagsOf = (id: string) => (data.tags?.bots[id] ?? []).flatMap((t) => tagDef.get(t) ?? []);
	const tagCounts = $derived.by(() => {
		const counts = new Map<string, number>();
		for (const b of bots) for (const t of tagsOf(b.id)) counts.set(t.id, (counts.get(t.id) ?? 0) + 1);
		return counts;
	});
	const shownTags = $derived(
		colourBy === 'tags' && data.tags
			? new Map(bots.map((b) => [b.id, tagsOf(b.id).filter((t) => !hiddenTags.includes(t.id))]))
			: null
	);
	function toggleTag(id: string) {
		hiddenTags = hiddenTags.includes(id) ? hiddenTags.filter((t) => t !== id) : [...hiddenTags, id];
	}

	const chosen = $derived(selected === null ? null : bots[selected]);
	const chosenInfo = $derived(chosen ? info.get(chosen.id) : undefined);
</script>

<svelte:head>
	<title>{title} style map · robocode-s</title>
</svelte:head>

<div class="container">
	<p class="crumbs">
		<a href={resolve('/rankings')}>Rankings</a> /
		<a href={resolve('/rankings/[rumble]', { rumble })}>{title}</a> /
	</p>
	<h1>{title} style map</h1>
	<SampleNotice />

	{#if data.siblings.length > 1}
		<nav class="classes" aria-label="Weight class or authors">
			{#each data.siblings as s (s.id)}
				<a href={resolve('/map/[rumble]', { rumble: s.id })} aria-current={s.id === rumble ? 'page' : undefined}>
					{className(s)}
				</a>
			{/each}
		</nav>
	{/if}

	{#if !data.map}
		<div class="none">
			{#if data.summary.division === 'masked'}
				<p>Masked has no style maps yet.</p>
			{:else}
				<p>
					{title} has no style map yet. A map needs at least {MIN_BOTS} bots that have fought a
					quarter of their opponents; {title} has {formatCount(data.summary.bots)}
					{data.summary.bots === 1 ? 'bot' : 'bots'}{data.summary.bots >= MIN_BOTS ? ', too few of them that far' : ''}.
					The map appears here by itself once there are enough.
				</p>
			{/if}
			{#if data.general}
				<p>
					Until then, its bots are on the
					<a href={resolve('/map/[rumble]', { rumble: data.general.id }) + (wanted === null ? '' : `?bot=${encodeURIComponent(wanted)}`)}
						>general {rumbleName(data.general)} style map</a
					>.
				</p>
			{/if}
		</div>
	{:else}
		<p class="lede">
			Bots close together have similar strengths and weaknesses: they beat, and lose to, the same
			opponents by more than their ratings predict. {colourBy === 'tags'
				? 'Colour is behaviour, as seen in recorded battles.'
				: 'Colour is APS.'} Click a bot to see the bots that play most like it.
		</p>

		<div class="tools">
			<p class="muted">
				{formatCount(bots.length)} bots · updated daily, last on {formatDate(data.map.generatedAt)}
			</p>
			<form class="search" onsubmit={find}>
				<label>
					<span class="visually-hidden">Find a bot</span>
					<input type="search" list="map-bots" placeholder="Find a bot" bind:value={search} {oninput} />
				</label>
				<datalist id="map-bots">
					{#each bots as b (b.id)}<option value={b.id}></option>{/each}
				</datalist>
			</form>
		</div>

		{#if data.tags && tagDefs.length > 0}
			<div class="colour">
				<div class="switch" role="radiogroup" aria-label="Colour by">
					<span class="muted">Colour by</span>
					<label
						><input type="radio" name="colour" checked={colourBy === 'aps'} onchange={() => setColour('aps')} /> APS</label
					>
					<label
						><input type="radio" name="colour" checked={colourBy === 'tags'} onchange={() => setColour('tags')} /> Behaviour</label
					>
				</div>
				{#if colourBy === 'tags'}
					<div class="chips">
						<button type="button" class="chip all" onclick={() => (hiddenTags = [])}>All</button>
						<button type="button" class="chip all" onclick={() => (hiddenTags = tagDefs.map((t) => t.id))}>None</button>
						{#each tagDefs as t (t.id)}
							<button
								type="button"
								class="chip"
								aria-pressed={!hiddenTags.includes(t.id)}
								title={t.description}
								onclick={() => toggleTag(t.id)}
							>
								<i style:background={tagDef.get(t.id)?.color}></i>{t.name}
								<span class="muted">{tagCounts.get(t.id) ?? 0}</span>
							</button>
						{/each}
					</div>
				{/if}
			</div>
		{/if}

		{#if unplacedWanted}
			<p class="notice">
				{shortName(wanted ?? '')} isn't on the map yet: it has fought fewer than a quarter of the
				other bots. It appears once it has.
			</p>
		{/if}

		<div class="layout">
			<StyleMapChart {bots} {info} {selected} onselect={select} tags={shownTags} />

			<aside class="panel">
				{#if chosen}
					<h2>
						<a href={resolve('/bot/[id]', { id: chosen.id }) + `?rumble=${encodeURIComponent(rumble)}`}>{shortName(chosen.id)}</a>
					</h2>
					{#if chosenInfo}
						<p class="muted">#{chosenInfo.rank} · APS {formatNumber(chosenInfo.aps, 2)}</p>
					{/if}
					{#if data.tags}
						{@const own = tagsOf(chosen.id)}
						{#if own.length > 0}
							<ul class="own-tags">
								{#each own as t (t.id)}
									<li><i style:background={t.color}></i><strong>{t.name}</strong>: {t.description}</li>
								{/each}
							</ul>
						{/if}
					{/if}
					<h3>Plays most like</h3>
					<ol class="near">
						{#each chosen.near as [j, distance] (j)}
							{@const other = bots[j]}
							<li>
								<!-- A row: a long name wraps beside its distance instead of pushing it down. -->
								<span class="row">
									<button type="button" class="link" onclick={() => select(j)}>{shortName(other.id)}</button>
									<a
										class="num"
										href={resolve('/compare/[rumble]/[a]/[b]', { rumble, a: chosen.id, b: other.id })}
										title="Compare opponent by opponent. Style distance: their results differ by about {formatNumber(distance, 1)} points per opponent once strength is taken out"
										>{formatNumber(distance, 1)}</a
									>
								</span>
							</li>
						{/each}
					</ol>
					<p class="note muted">
						By style distance: how much their results differ per opponent, in score points, once
						strength is taken out. The map only approximates it; this list is exact. Click a distance
						to compare the two.
					</p>
				{:else}
					<p class="muted">Click a dot, or find a bot, to see the bots that play most like it.</p>
				{/if}
			</aside>
		</div>

		<details class="method">
			<summary>How the map is made</summary>
			<p>
				A model explains every pairing score by the two bots' strengths plus {data.map.rank}
				rock-paper-scissors patterns: in each, some kinds of bots do better against others than
				strength alone predicts. It is fitted to all pairings, weighted by battles. The number of
				patterns was checked against pairings the model was not shown: more patterns predict a little
				better still, but cost more to compute every day. A bot's style is
				what the patterns say about it, with its strength taken out, so a weak bot and a strong bot
				can play alike.
			</p>
			<p>
				The style distance of two bots is how much their expected results differ, opponent by
				opponent, after taking their strengths out (root mean square over the whole field, in score
				points at an even match). The map is a t-SNE layout of these distances. It keeps
				neighbourhoods: {formatNumber(data.map.trustworthiness * 100, 0)}% trustworthy at 10
				neighbours. It does not keep the distances between groups, so read clusters, not the
				space between them. Each day's map starts from the previous one, so bots move only as their
				results change.
			</p>
			{#if data.map.unplaced.length > 0}
				<p>
					Not on the map yet ({formatCount(data.map.unplaced.length)}): bots that have fought fewer
					than a quarter of the field, whose style the model can't pin down yet:
					{#each data.map.unplaced as id, k (id)}<a href={resolve('/bot/[id]', { id })}>{shortName(id)}</a
						>{k < data.map.unplaced.length - 1 ? ', ' : '.'}{/each}
				</p>
			{/if}
		</details>
	{/if}
</div>

<style>
	.none {
		max-width: 46rem;
	}
	.classes {
		display: flex;
		gap: 0.25rem;
		flex-wrap: wrap;
		margin-bottom: 1rem;
	}
	.classes a {
		padding: 0.25rem 0.75rem;
		border: 1px solid var(--line);
		border-radius: var(--radius);
		color: var(--text-2);
		text-decoration: none;
	}
	.classes a[aria-current='page'] {
		background: var(--panel-2);
		border-color: var(--line-strong);
		color: var(--text);
	}
	.lede {
		max-width: 48rem;
		color: var(--text-2);
	}
	.tools {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		flex-wrap: wrap;
		margin-bottom: 0.6rem;
		font-size: 0.85rem;
	}
	.tools p {
		margin: 0;
	}
	.layout {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 16rem;
		gap: 1rem;
		align-items: start;
	}
	@media (max-width: 52rem) {
		.layout {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	aside {
		padding: 0.8rem 1rem;
	}
	aside h2 {
		margin: 0 0 0.2rem;
		font-size: 1.1rem;
	}
	aside h3 {
		font-size: 0.85rem;
		margin: 0.8rem 0 0.3rem;
		color: var(--text-2);
	}
	.near {
		margin: 0;
		padding-left: 1.4rem;
	}
	.near li {
		padding: 0.12rem 0;
	}
	.near .row {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: 0.5rem;
	}
	.near .row button {
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.near .num {
		flex: none;
		font-size: 0.85rem;
	}
	button.link {
		background: none;
		border: none;
		padding: 0;
		color: var(--link, var(--text));
		cursor: pointer;
		font: inherit;
		text-align: left;
	}
	button.link:hover {
		text-decoration: underline;
	}
	.note {
		font-size: 0.8rem;
	}
	.notice {
		font-size: 0.9rem;
	}
	.colour {
		margin-bottom: 0.6rem;
		font-size: 0.85rem;
	}
	.switch {
		display: flex;
		gap: 0.8rem;
		align-items: center;
		flex-wrap: wrap;
	}
	.switch label {
		display: inline-flex;
		gap: 0.3rem;
		align-items: center;
		cursor: pointer;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.3rem;
		margin-top: 0.5rem;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		padding: 0.15rem 0.55rem;
		border: 1px solid var(--line);
		border-radius: 999px;
		background: var(--panel);
		color: var(--text);
		font: inherit;
		cursor: pointer;
	}
	.chip.all {
		color: var(--text-2);
	}
	.chip[aria-pressed='false'] {
		opacity: 0.45;
	}
	.chip i,
	.own-tags i {
		display: inline-block;
		width: 0.65rem;
		height: 0.65rem;
		border-radius: 50%;
		flex: none;
	}
	.own-tags {
		list-style: none;
		margin: 0.5rem 0 0;
		padding: 0;
		font-size: 0.85rem;
		color: var(--text-2);
	}
	.own-tags li {
		margin-bottom: 0.3rem;
	}
	.own-tags i {
		margin-right: 0.35rem;
	}
	.method {
		margin-top: 1.5rem;
		max-width: 48rem;
		color: var(--text-2);
		font-size: 0.9rem;
	}
	.method summary {
		cursor: pointer;
		color: var(--text);
	}
</style>
