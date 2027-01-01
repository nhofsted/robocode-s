# 0038. People delete their own accounts

- Status: Accepted
- Date: 2027-01-01

## Context

The rumble stores GitHub profiles, tokens and, on every posted result, the account number of who ran it (400 days). The [privacy policy](../../web/src/routes/docs/privacy/+page.md) needs a deletion that people can do themselves (the owner's wish), without losing the battles others' rankings rest on. Two things stand in the way: the table has no index by user, and a deletion must not become a way out of a quarantine.

## Decision

- **A button on the account page**, for a browser session only, confirmed by typing the login.
- **The account goes at once:** profile, tokens, sessions, ownership of bots. What needs a walk over the log goes to the daily `cleanup`, through a request file in the state bucket.
- **Results stay, without the account number:** the log items' uid becomes `deleted`. Cancelling them, as for a ban, would throw away honest work of months.
- **The person chooses what happens to their bots:** they stay without an owner, or are taken down. There is no default.
- **Short-lived items expire** instead of being rewritten (at most 90 days); the policy says so.
- **A penalty outlives the account** until its window ends (90 days), with the account number and nothing else.

## Consequences

- After a penalty-free deletion the same person starts over as a new user, with their battles checked more often again.
- A bot kept without an owner can only be given back by an admin claim.
- New data with a uid in it must either expire within 90 days or be added to `cleanup`'s deletions and to the policy.
