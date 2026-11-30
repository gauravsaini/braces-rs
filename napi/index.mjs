/**
 * braces-rs — ESM entry point.
 *
 * The implementation lives in the CommonJS wrapper (`index.js`, which
 * loads the native binding via `binding.js`); this module only re-exports
 * it with ESM shape so both of these work:
 *
 *   import braces from "braces-rs";
 *   import { expand, compile } from "braces-rs";
 *
 * Types for the ESM surface live in `index.d.mts`.
 */
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const braces = require("./index.js");

export default braces;
export const expand = braces.expand;
export const compile = braces.compile;
export const create = braces.create;
export const parse = braces.parse;
export const stringify = braces.stringify;
export const expandMany = braces.expandMany;
