import type { PromptPolicy } from './prompts';

// Highest priority first: when several are due, a launch asks the first one
// that applies.
export const SHARING_PROMPT: PromptPolicy = { id: 'sharing-level-v1', delayDays: 0, minLaunches: 1, gapDays: 14, maxAsks: 3, replaces: { id: 'price-sharing-v1', asks: 3 } };
// Once a calendar year for as long as the app is used, after two weeks of use.
export const SUPPORT_PROMPT: PromptPolicy = { id: 'support-v1', delayDays: 14, minLaunches: 1, gapDays: 14, maxAsks: Number.POSITIVE_INFINITY, yearly: true };
export const SUPPORT_URL = 'https://tennoworth.app/support/';
export const PROMPT_ORDER = [SHARING_PROMPT, SUPPORT_PROMPT];
