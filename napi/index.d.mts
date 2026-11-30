/**
 * braces-rs — TypeScript definitions for the ESM entry point
 * (`napi/index.mjs`).
 *
 * The runtime values are the same functions typed in `index.d.ts`; this
 * file only restates them with ESM export shape (default + named) so
 * `import { expand } from "braces-rs"` typechecks. The `require`
 * condition of the `exports` map uses `index.d.ts` directly.
 */
import braces = require("./index");

export default braces;
export declare const expand: typeof braces.expand;
export declare const compile: typeof braces.compile;
export declare const create: typeof braces.create;
export declare const parse: typeof braces.parse;
export declare const stringify: typeof braces.stringify;
export declare const expandMany: typeof braces.expandMany;
export type {
  BracesOptions,
  BracesAstNode,
  BracesAstNodeType,
} from "./index.js";
