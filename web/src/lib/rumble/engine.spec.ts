// SPDX-License-Identifier: EPL-2.0
import { expect, test } from 'vitest';
import { engineName } from './engine.ts';

test('an engine version is shown as its classic version', () => {
	expect(engineName(1)).toBe('1.13.0');
	expect(engineName(2)).toBe('1.14.0');
	expect(engineName(9)).toBe('#9');
});
