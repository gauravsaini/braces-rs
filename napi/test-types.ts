/**
 * test-types.ts — dev-only TypeScript consumer smoke test for
 * `index.d.ts` / `index.d.mts`. Not shipped (excluded from the
 * package `files` list). Typechecked by `npm run typecheck` and CI:
 *
 *   npx tsc --noEmit --strict --target es2022 --module nodenext \
 *     --moduleResolution nodenext index.d.ts index.d.mts test-types.ts
 *
 * Every line below must compile; if the public types drift from
 * `index.js`, this file is where it shows up first.
 */
import braces = require("./index");
import { BracesOptions, BracesAstNode } from "./index";

const opts: BracesOptions = { expand: true, nodupes: true, rangeLimit: 100 };
const expanded: string[] = braces.expand("{a,b}", opts);
const compiled: string = braces.compile("{a,b}");
const created: string | string[] = braces.create("{1..3}", { expand: true });
const ast: BracesAstNode = braces.parse("{a,b}");
const str: string = braces.stringify(ast);
const batch: string[][] = braces.expandMany(["{a,b}", "{1..3}"]);
const def: string[] = braces("{a,b}");
const defExp: string[] = braces("{a,b}", { expand: true });
const nodeType: string = ast.type;
const kids: BracesAstNode[] | undefined = ast.nodes;
const withFn: string[] = braces.expand("{1..3}", {
  transform: (v: number) => "N" + v,
});

// ESM surface (typed by index.d.mts; runtime import is index.mjs).
import esmDefault, { expand as esmExpand } from "./index.mjs";

const esmOut: string[] = esmDefault.expand("{a,b}");
const esmOut2: string[] = esmExpand("{a,b}");

export { expanded, compiled, created, ast, str, batch, def, defExp, nodeType, kids, withFn, esmOut, esmOut2 };
