import { error, isHttpError } from '@sveltejs/kit';
import { loadIndex, loadMap, loadRankings, loadTags } from '#lib/rumble/data.ts';
import { inSiteOrder } from '#lib/rumble/format.ts';
import type { StyleMap, StyleTags } from '#lib/rumble/types.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch, params }) => {
	const [index, rankings, map] = await Promise.all([
		loadIndex(fetch),
		loadRankings(fetch, params.rumble),
		// A rumble with too few bots has no map; the page says so.
		loadMap(fetch, params.rumble).catch((e: unknown): StyleMap | null => {
			if (isHttpError(e) && e.status === 404) return null;
			throw e;
		})
	]);
	const summary = index.rumbles.find((r) => r.id === params.rumble);
	if (!summary) error(404, `No rumble ${params.rumble}.`);
	const siblings = inSiteOrder(index.rumbles.filter((r) => r.division === summary.division));
	// Where a rumble without a map sends its visitors: the general map its bots are on. Masked's
	// bots are 1v1's.
	const generalId = summary.division === 'masked' ? '1v1' : summary.division;
	const general = generalId === summary.id ? undefined : index.rumbles.find((r) => r.id === generalId);
	// Tags are optional: the map works without them.
	const tags = await loadTags(fetch, summary.division).catch((e: unknown): StyleTags | null => {
		if (isHttpError(e) && e.status === 404) return null;
		throw e;
	});
	return { summary, siblings, general, rankings, map, tags };
};
