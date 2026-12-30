// SPDX-License-Identifier: EPL-2.0

/** The newest classic Robocode release whose battles each engine version fights. */
const NAMES: Record<number, string> = { 1: '1.13.0', 2: '1.14.0' };

/** How an engine version is shown, as `engine_name` in crates/engine. */
export function engineName(version: number): string {
	return NAMES[version] ?? `#${version}`;
}
