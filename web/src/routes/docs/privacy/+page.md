---
title: Privacy policy
description: What robocode-s and its rumble store about you, what they send and to whom, how long it is kept, and how to have it removed.
---

*Last changed: 1 January 2027.*

This policy covers the robocode-s programs (the `robocode-s` command line and the `robocode-s-gui` app, however you installed them), this website and the robocode-s rumble. They are made and run by Nick Hofstede, who is responsible for the data described here ([contact](#contact)).

In short:

- Battles run on your own computer. Your robots and battles stay there unless you submit a bot, contribute to the rumble, or use another machine for a battle.
- There are no advertisements, no analytics and no usage statistics, and your data is not sold.
- You need an account only for the rumble. It uses your public GitHub profile.
- What you submit to the rumble (robot jars) is **public**.

## On your computer

The programs keep these files in your user account. They are not sent to us, except where the next sections say so.

- **Settings:** options, robot folders, the robots of your last battle, and the address of the last battle you watched.
- **Robot data:** the files robots save between battles, by robot name and version.
- **Jar caches:** robot jars downloaded for rumble battles (up to 2 GiB by default) or for a runner agent.
- **Logs:** starts, exits and crashes of the programs, and the rumble client's log.
- **Rumble sign-in:** your GitHub login and the upload token.
- **Results** that are waiting to be posted to the rumble.
- **The Java runtime,** and the state of the update check.
- **A certificate and key,** if you let other machines connect to a battle.

| System | Settings and sign-in | Everything else |
|---|---|---|
| Windows | `%APPDATA%\robocode-s` | `%LOCALAPPDATA%\robocode-s` |
| Linux | `~/.config/robocode-s` | `~/.local/share/robocode-s` |
| macOS | `~/Library/Application Support/robocode-s` | the same folder |

Recordings are saved where you choose. Uninstalling the programs can leave these folders in place; delete them to remove the data.

## What the programs send

**Without an account,** the programs make these requests:

- **Update check:** at most once a day, an installed release fetches a small file from this website. The request holds the version of robocode-s, your operating system and processor type. Turn it off in the GUI's options, or set the environment variable `ROBOCODES_NO_UPDATE_CHECK`. An update is downloaded from GitHub only after you agree.
- **Java runtime:** the first battle downloads it from GitHub, unless you choose your own Java.
- **Replays:** when you run a round of a rumble replay again in the GUI, it downloads the bots it needs from this website.

**When you contribute battles to the rumble,** the client sends:

- your upload token, the version of robocode-s, your operating system and processor type, the kind of sandbox, and how many battles you run at once;
- the results of the rumble's battles: scores, turns, run times, hashes, tank colours and, for some rounds, a replay track;
- when a robot fails to start or crashes, the end of its error output. This can hold whatever the robot or Java printed.

It does not send your own robots, your local battles or other files.

**When you sign in from a program,** it also sends your computer's name, which labels the upload token so that you can recognise it on your [account page](/account).

## Battles over several machines

You can let [runner agents](/docs/cli/agent) on other machines run a battle's robots, and let others watch a battle live. This happens only when you start it, and only with machines that have the address and token you set. They connect directly to each other: nothing passes through us.

- **An agent receives** the jars of the robots it runs and the data of the battle. It returns the robots' output and error output, its platform and its number of slots.
- **An agent keeps** the jars, and the files its robots save, in its data folder until someone deletes them.
- **A viewer receives** what happens in the battle, including the robots' output.

Connections to other machines are encrypted with TLS and need the token. We don't control these machines: whoever runs them decides what happens with the data there, so use only machines you trust.

## Your rumble account

You sign in with GitHub, which tells us your public profile. We ask for no further permissions, don't store your e-mail address, and ask GitHub to delete its access token right after the sign-in. We store:

- your GitHub login, name, account number and account creation date;
- the country you choose, if any, and whether you are hidden from the contributors list;
- your number of battles, reputation and verification results, and the times you joined, first posted and last posted;
- the bots you own;
- your upload tokens and sessions: a hash (never the token itself), the label, and when each was created and last used.

We use this to run the rumble: to know who owns a bot, to check results and to stop abuse.

**Cookies.** Signing in on the website sets one cookie that keeps you signed in, for 30 days and renewed while you use it, and one that protects the sign-in itself, for 10 minutes. There are no other cookies.

## What is public

- **Bots you submit:** the jar with everything in it (source code too, if you included it), and its name, version, author, description, homepage and country flag. Anyone can download it, and volunteers' computers run it.
- **Rankings, results and replays** of those bots.
- **The [contributors list](/contributors):** your GitHub login, country, tier, number of battles and the date of your first battles (for early volunteers, the date you first signed in). You can hide yourself on your [account page](/account).

Don't put secrets or personal data in a robot jar. Others may keep copies of what was public, and we can't delete those.

The rumble also lists bots from the RoboWiki's public participant lists, with their authors' names and flags. Their authors can have them removed in the same way.

## Who else handles the data

- **Amazon Web Services** hosts the website and the rumble. The rumble's data is stored in Ireland; the website is delivered from servers around the world.
- **GitHub** handles sign-ins, hosts the downloads and holds the issues you open. Its [privacy statement](https://docs.github.com/site-policy/privacy-policies/github-privacy-statement) applies there.
- **Volunteers** run the battles. They receive the jars, not your account data.

Like any web server, these services see your IP address when you connect. We use it briefly in memory to limit sign-in attempts, and we don't store it with your account or keep access logs of the website.

We share nothing else, unless the law obliges us to.

## How long it is kept

| Data | Kept |
|---|---|
| Account | until you delete it |
| Your account number in daily copies of the battle counters | 14 days, or a few days after you delete your account |
| Browser sessions | 30 days after the last renewal, or until you sign out |
| Upload tokens | until you revoke them |
| Posted results, with your account number | 400 days; if you delete your account, the number is removed from them within a few days |
| Receipts of posted results, with your account number | 7 days |
| Results waiting for verification | 30 days |
| Server logs | 7 days |
| Alerts about wrong results or abuse, which can hold your account number | 90 days |
| Penalty for wrong results, if you delete your account during it | up to 90 days |
| Uploaded jars that were not submitted | about 1 day |
| Submitted jars, old versions included | until the bot is removed |
| Replays | until the bot's version is replaced or removed |
| Rankings and statistics of bots | as long as the rumble runs, or until the bot is removed |

## Security

Everything sent to the website and the rumble is encrypted with HTTPS. Stored files are encrypted, tokens are stored only as hashes, and only the rumble's operator has access to the stored account data. Robots run in a sandbox by default where the system has one, without network access or access to your files; the [sandboxes](/docs/cli#sandboxes) section says what each system supports. No system is perfectly secure: please report a problem you find.

## Your choices

- **Use robocode-s without an account.** Only the rumble needs one.
- **Stop contributing** at any time: stop the client, or switch Contribute off in the GUI.
- **Sign out and revoke tokens** on your [account page](/account), or with `robocode-s rumble logout`.
- **Hide yourself** from the contributors list, and change or remove your country, on your [account page](/account).
- **Have a bot removed:** ask us, or choose it when you delete your account. The jar and its replays are deleted, and the bot disappears from the rankings.
- **Delete your account** yourself, on your [account page](/account); see [below](#deleting-your-account).
- **See or correct your account data:** your account page shows it. Your login and name are updated from GitHub when you sign in. Ask us for anything else.

We ask for your agreement by what you start yourself: signing in, submitting a bot, contributing battles or connecting an agent. You can stop each of these, as described above. Depending on where you live, the law may give you more rights, such as the right to object or to complain to your data protection authority.

## Deleting your account

Choose **Delete account** on your [account page](/account). If you can't sign in, [ask us](#contact).

- **At once:** your profile (login, name, country, counters, reputation), your upload tokens and your sessions are deleted. Other browsers and programs are signed out within 5 minutes.
- **Your bots:** you choose. Either they stay in the rumble without an owner, and keep the author name and homepage that are in them; or they are taken down, and the daily cleanup deletes their jars and replays.
- **Within about 6 hours:** your login leaves the contributors list and your bots' pages.
- **Within a few days:** your account number is removed from the results log and the daily counters. Previous copies of those files are deleted 7 days later.
- **What stays:** the scores you contributed, in the averages of the rankings, without your name or number. For a robot that often failed, the statistics hold a short code calculated from the account number of up to three people who reported it; it goes when the robot runs well again or is removed.
- **What expires by itself:** receipts of posted results (7 days), results waiting for verification (30 days) and alerts (90 days) can still hold your account number.
- **Penalties:** if your results were found wrong in the last 90 days, we keep that fact with your account number for up to 90 days more, so that deleting an account doesn't lift a penalty. An account that is banned can't sign in: ask us, and we will delete what isn't needed to keep the ban.

GitHub keeps its own list of the apps you authorized: you can [revoke robocode-s there](https://github.com/settings/applications). The files on your own computer stay until you delete them; `robocode-s rumble logout` removes the sign-in.

You can sign in again later. That makes a new, empty account.

## Contact

Write to Nick Hofstede at [nick.hofstede@gmail.com](mailto:nick.hofstede@gmail.com) about your data or this policy. For a request about an account, say which GitHub login it is about; we may ask you to show that it is yours, for example with a message from that GitHub account. We keep your message only as long as we need it to handle the request.

For anything that isn't private, you can also open an [issue on GitHub](https://github.com/nhofsted/robocode-s/issues). Issues are public.

## Changes

When this policy changes, the date at the top changes with it. Earlier versions are in the [page's history](https://github.com/nhofsted/robocode-s/commits/main/web/src/routes/docs/privacy/+page.md).
