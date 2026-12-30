<script lang="ts">
	// Shown while a rumble fights its pairings again on a new engine version (ADR 0036).
	import { engineName } from '../rumble/engine.ts';
	import type { RumbleSummary } from '../rumble/types.ts';

	let { summary }: { summary: RumbleSummary | undefined } = $props();
	const move = $derived(summary?.moving);
	// Rounded down: 100% only when it is done.
	const percent = $derived(move ? Math.floor((100 * move.fought) / Math.max(1, move.pairings)) : 0);
</script>

{#if summary && move}
	<p class="notice">
		<strong>Moving to engine {engineName(summary.engineVersion)}.</strong>
		{percent}% of the pairings have been fought on it so far. The others still count with their scores
		from engine {engineName(move.from)}, which fade as the pairings are fought again.
	</p>
{/if}
