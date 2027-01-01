<script lang="ts">
	import { resolve } from '$app/paths';
	import Flag from '#lib/components/Flag.svelte';
	import SignInPrompt from '#lib/components/SignInPrompt.svelte';
	import {
		ApiError,
		deleteAccount,
		getMyBots,
		getTokens,
		revokeToken,
		updateMe,
		type TokenInfo,
		type Tier
	} from '#lib/api.ts';
	import { COUNTRIES, OTHER_FLAGS } from '#lib/countries.ts';
	import { formatCount, formatDate } from '#lib/rumble/format.ts';
	import { session } from '#lib/session.svelte.ts';

	const TIERS: Record<Tier, string> = {
		new: 'New: a share of your battles is re-run by others to check them.',
		verifier: 'Verifier: trusted to run verification and probation battles.',
		quarantined: 'Quarantined: your results are being re-checked.',
		banned: 'Banned.'
	};

	const me = $derived(session.me);

	let tokens: TokenInfo[] | undefined = $state();
	let tokensError = $state('');
	let message = $state('');
	let problem = $state('');
	let busy = $state(false);

	// Deleting the account.
	let confirmLogin = $state('');
	let ownBots: string[] | undefined = $state();
	let botsChoice: 'keep' | 'remove' | undefined = $state();
	let deleteProblem = $state('');
	let deleted = $state(false);
	const confirmed = $derived(
		!!me && confirmLogin.trim().toLowerCase() === me.login.toLowerCase() &&
			(ownBots?.length === 0 || botsChoice !== undefined)
	);

	/** The bots the user still has in the rumble, asked for when the section is opened. */
	function loadBots(e: Event) {
		if (!(e.currentTarget as HTMLDetailsElement).open || ownBots) return;
		deleteProblem = '';
		getMyBots().then(
			(list) => (ownBots = list.filter((b) => b.state !== 'removed').map((b) => b.id)),
			(e: unknown) => (deleteProblem = text(e))
		);
	}

	async function remove(e: SubmitEvent) {
		e.preventDefault();
		if (!confirmed || !ownBots) return;
		busy = true;
		deleteProblem = '';
		try {
			await deleteAccount(confirmLogin.trim(), botsChoice ?? 'keep');
			deleted = true;
			session.signedOut();
		} catch (e) {
			deleteProblem = text(e);
		} finally {
			busy = false;
		}
	}

	$effect(() => {
		if (session.state !== 'in') return;
		getTokens().then(
			(list) => (tokens = list),
			(e: unknown) => (tokensError = text(e))
		);
	});

	const text = (e: unknown) => (e instanceof ApiError ? e.message : 'Something went wrong.');

	async function change(what: { country?: string | null; hidden?: boolean }, done: string) {
		busy = true;
		message = problem = '';
		try {
			await updateMe(what);
			await session.load(true);
			message = done;
		} catch (e) {
			problem = text(e);
		} finally {
			busy = false;
		}
	}

	async function revoke(t: TokenInfo) {
		const own = t.current;
		if (!confirm(own ? 'Revoke this browser session? You will be signed out.' : `Revoke "${t.label ?? t.id}"? Whatever uses it must sign in again.`)) return;
		problem = '';
		try {
			await revokeToken(t.id);
			if (own) await session.signOut();
			else tokens = tokens?.filter((x) => x.id !== t.id);
		} catch (e) {
			problem = text(e);
		}
	}

	const percent = (v: number) => `${(v * 100).toFixed(1)}%`;
</script>

<svelte:head>
	<title>Account · robocode-s</title>
</svelte:head>

<div class="container page">
	<h1>Account</h1>

	{#if deleted}
		<p class="ok" role="status">Your account is deleted and you are signed out.</p>
		<p>
			The contributors list and bot pages follow at their next update, within about 6 hours. Your
			account number leaves the results log within a few days. The
			<a href={resolve('/docs/privacy')}>privacy policy</a> says what is kept, and for how long.
		</p>
		<p>
			GitHub still lists robocode-s among the apps you authorized. You can
			<a href="https://github.com/settings/applications" rel="external">revoke that on GitHub</a>.
			To remove the sign-in from a computer, run <code>robocode-s rumble logout</code> there.
		</p>
	{:else if session.state !== 'in' || !me}
		<SignInPrompt reason="to see your account, contribution counters and bots" />
	{:else}
		<p class="lead">
			Signed in as <strong>{me.login}</strong>{me.name ? ` (${me.name})` : ''}, since
			{formatDate(me.since)}.
			<a href={resolve('/account/bots')}>My bots</a> · <a href={resolve('/submit')}>Submit a bot</a>
		</p>

		{#if message}<p class="ok" role="status">{message}</p>{/if}
		{#if problem}<p class="error" role="alert">{problem}</p>{/if}

		<div class="grid">
			<section class="panel">
				<h2>Profile</h2>
				<p>
					<label>
						Country
						<select
							disabled={busy}
							value={me.country ?? ''}
							onchange={(e) => change({ country: e.currentTarget.value || null }, 'Country saved.')}
						>
							<option value="">Not shown</option>
							{#each COUNTRIES as c (c.code)}
								<option value={c.code}>{c.name}</option>
							{/each}
							<optgroup label="Other flags">
								{#each OTHER_FLAGS as c (c.code)}
									<option value={c.code}>{c.name}</option>
								{/each}
							</optgroup>
						</select>
					</label>
					{#if me.country}<Flag code={me.country} height={14} />{/if}
				</p>
				<p class="check">
					<label>
						<input
							type="checkbox"
							disabled={busy}
							checked={me.hidden ?? false}
							onchange={(e) =>
								change(
									{ hidden: e.currentTarget.checked },
									e.currentTarget.checked
										? 'You are hidden from the contributors list at its next update.'
										: 'You are listed on the contributors list at its next update.'
								)}
						/>
						Hide me from the <a href={resolve('/contributors')}>contributors list</a>
					</label>
				</p>
				<p class="muted small">
					The list shows your GitHub login, country and battle counts. It is rebuilt every 6
					hours, together with the rankings.
				</p>
			</section>

			<section class="panel">
				<h2>Contribution</h2>
				<p><strong>{me.tier}</strong>. {TIERS[me.tier]}</p>
				<dl>
					<dt>Reputation</dt>
					<dd class="num">{formatCount(me.reputation)}</dd>
					<dt title="The share of your battles that other volunteers re-run to check them">Verify rate</dt>
					<dd class="num">{percent(me.verifyRate)}</dd>
					<dt title="A melee battle counts as five: it takes about five times the CPU of a 1v1 battle">Battles contributed</dt>
					<dd class="num">{formatCount(me.battles)}</dd>
					<dt>Verified matches</dt>
					<dd class="num">{formatCount(me.verifiedMatches)}</dd>
					<dt>Mismatches</dt>
					<dd class="num">{formatCount(me.mismatches)}</dd>
				</dl>
				<p class="muted small">
					How to contribute: <a href={resolve('/download')}>Download</a>, then
					<code>robocode-s rumble login</code> and <code>robocode-s rumble run</code>.
				</p>
			</section>
		</div>

		<section class="tokens">
			<h2>Upload tokens and sessions</h2>
			<p class="muted">
				The command line and the GUI sign in with an upload token (<code>robocode-s rumble
				login</code>); browsers use a session. Revoke what you no longer use: it stops working
				within 5 minutes.
			</p>
			{#if tokensError}
				<p class="error" role="alert">{tokensError}</p>
			{:else if !tokens}
				<p class="muted">Loading…</p>
			{:else}
				<div class="table-scroll">
					<table class="data">
						<thead>
							<tr><th>Kind</th><th>Label</th><th>Created</th><th>Last used</th><th></th></tr>
						</thead>
						<tbody>
							{#each tokens as t (t.id)}
								<tr>
									<td>{t.kind === 'upload' ? 'Upload token' : 'Browser session'}{t.current ? ' (this one)' : ''}</td>
									<td>{t.label ?? ''}</td>
									<td>{formatDate(t.created)}</td>
									<td>{t.lastUsed ? formatDate(t.lastUsed) : 'never'}</td>
									<td class="num"><button class="danger" onclick={() => revoke(t)}>Revoke</button></td>
								</tr>
							{:else}
								<tr><td colspan="5" class="muted">No tokens.</td></tr>
							{/each}
						</tbody>
					</table>
				</div>
			{/if}
		</section>

		<section class="tokens">
			<h2>Delete account</h2>
			<details ontoggle={loadBots}>
				<summary>Delete my account…</summary>
				<p>
					This deletes your profile, counters, reputation, upload tokens and sessions, at once and
					for good. The results you contributed stay in the rankings, without your name. The
					<a href={resolve('/docs/privacy')}>privacy policy</a> has the details.
				</p>
				{#if deleteProblem}<p class="error" role="alert">{deleteProblem}</p>{/if}
				{#if ownBots}
					<form onsubmit={remove}>
						{#if ownBots.length > 0}
							<fieldset disabled={busy}>
								<legend>Your bots ({ownBots.join(', ')})</legend>
								<label>
									<input type="radio" name="bots" value="keep" bind:group={botsChoice} />
									Keep them in the rumble, without an owner. You can't update or retire them
									any more; their jars stay public.
								</label>
								<label>
									<input type="radio" name="bots" value="remove" bind:group={botsChoice} />
									Remove them: all versions, their jars, replays and rankings. This can't be
									undone.
								</label>
							</fieldset>
						{/if}
						<p>
							<label>
								Type your GitHub login, <strong>{me.login}</strong>, to confirm
								<input
									type="text"
									autocomplete="off"
									autocapitalize="off"
									spellcheck="false"
									disabled={busy}
									bind:value={confirmLogin}
								/>
							</label>
						</p>
						<button class="danger" type="submit" disabled={busy || !confirmed}>
							Delete my account
						</button>
					</form>
				{:else if !deleteProblem}
					<p class="muted">Loading…</p>
				{/if}
			</details>
		</section>
	{/if}
</div>

<style>
	.page {
		padding-top: 1.5rem;
		padding-bottom: 3rem;
	}
	.lead {
		color: var(--text-2);
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(20rem, 1fr));
		gap: 1rem;
		margin: 1.5rem 0;
		max-width: 56rem;
	}
	.panel {
		padding: 0.2rem 1.3rem 1rem;
		min-width: 0;
	}
	.check label {
		display: flex;
		gap: 0.5rem;
		align-items: baseline;
	}
	.small {
		font-size: 0.85rem;
	}
	dl {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: 0.2rem 1rem;
		margin: 0.5rem 0;
	}
	dt {
		color: var(--text-2);
	}
	dd {
		margin: 0;
	}
	.tokens {
		max-width: 56rem;
	}
	fieldset {
		border: 1px solid var(--line-strong);
		border-radius: var(--radius);
		margin: 1rem 0;
	}
	fieldset label {
		display: flex;
		gap: 0.5rem;
		align-items: baseline;
		margin: 0.4rem 0;
	}
	summary {
		cursor: pointer;
	}
	.ok {
		color: var(--radar);
	}
	.error {
		color: var(--danger);
	}
</style>
