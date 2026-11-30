'use strict';

/**
 * braces-rs — drop-in replacement for micromatch/braces v3.
 *
 * Hand-written public API layer over the generated napi-rs loader
 * (`binding.js`). The export shape mirrors the original exactly:
 * a callable default function with expand/compile/create/parse/stringify
 * attached. All heavy lifting happens in the Rust core; this file only
 * reproduces the reference's JS-level dispatch (string vs AST input),
 * maps napi's `Name: message` errors back to typed JS errors, and unpacks
 * the native layer's bulk string results.
 *
 * Bulk results cross the FFI boundary **packed** — one joined string plus
 * a Uint32Array of end-offsets — because creating one JS string per
 * element through N-API costs ~130ns/string, more than the reference's
 * whole per-element budget on large expansions. Unpacking slices the
 * joined string with `substring` (byte-identical results).
 */

const native = require('./binding.js');

/**
 * The napi layer surfaces errors as `Name: message`; rethrow them as typed
 * JS errors so the drop-in keeps instanceof fidelity (the reference throws
 * RangeError for rangeLimit, SyntaxError for maxLength, TypeError elsewhere).
 */
const TYPED = { RangeError, SyntaxError, TypeError };
const rethrow =
  (fn) =>
  (...args) => {
    try {
      return fn(...args);
    } catch (e) {
      const m = /^(RangeError|SyntaxError|TypeError): ([\s\S]*)$/.exec(e && e.message);
      if (m && TYPED[m[1]]) throw new TYPED[m[1]](m[2]);
      throw e;
    }
  };

/**
 * Empty/absent options cross as `undefined` — zero per-field N-API reads.
 * The native layer reads all 16 option fields on every call (it must:
 * property access follows the prototype chain, so inherited options are
 * honoured — G17), which costs ~3µs per call, more than a tiny expand
 * itself. So an empty PLAIN object short-circuits here, where the check
 * is nearly free: zero own enumerable keys AND a standard prototype
 * (`Object.prototype` or `null`) means no option can exist anywhere in
 * the chain. Anything else passes through untouched — in particular
 * `Object.create({expand: true})` (zero own keys, custom prototype)
 * keeps working, because the native layer reads it by property access.
 * (Known corner, same as the pre-review code: a non-enumerable option
 * prop, or a polluted `Object.prototype`, is missed by this check —
 * `Object.keys` only sees own enumerable keys.)
 */
const nopts = (o) => {
  if (o == null || typeof o !== 'object') return undefined;
  if (Object.keys(o).length === 0) {
    // A non-enumerable own option (e.g. a `defineProperty`'d `step`)
    // is still visible to the reference's property reads
    // (`exceedsLimit` sees it) even though no spread does — so only
    // short-circuit when there are no own keys at all. (F6 revised.)
    if (Object.getOwnPropertyNames(o).length === 0) {
      const proto = Object.getPrototypeOf(o);
      if (proto === Object.prototype || proto === null) return undefined;
    }
  }
  return o;
};

/** Unpack `{ offsets, data }` (end-offsets into one joined string). */
function unpackStrings(p) {
  const { offsets, data } = p;
  const out = new Array(offsets.length);
  let s = 0;
  for (let i = 0; i < offsets.length; i++) {
    const e = offsets[i];
    out[i] = data.substring(s, e);
    s = e;
  }
  return out;
}

/**
 * Unpack the single-string packed format used by expand/expandAst/bracesFn:
 * `[count: u32 as 2 chars][end-offsets: count × u32 as 2 chars][data]`.
 */
function unpackPacked(s) {
  const count = (s.charCodeAt(0) | (s.charCodeAt(1) << 16)) >>> 0;
  const out = new Array(count);
  const base = 2 + count * 2;
  let prev = 0;
  for (let i = 0; i < count; i++) {
    const off = (s.charCodeAt(2 + i * 2) | (s.charCodeAt(3 + i * 2) << 16)) >>> 0;
    out[i] = s.substring(base + prev, base + off);
    prev = off;
  }
  return out;
}

/** Unpack `{ offsets, rowEnds, data }` into an array of string arrays. */
function unpackBatch(p) {
  const { offsets, rowEnds, data } = p;
  const rows = new Array(rowEnds.length);
  let si = 0,
    s = 0;
  for (let r = 0; r < rowEnds.length; r++) {
    const end = rowEnds[r];
    const row = new Array(end - si);
    for (let i = si; i < end; i++) {
      const e = offsets[i];
      row[i - si] = data.substring(s, e);
      s = e;
    }
    rows[r] = row;
    si = end;
  }
  return rows;
}

const expandNative = rethrow(native.expand);
const expandAstNative = rethrow(native.expandAst);
const expandManyNative = rethrow(native.expandMany);
const compileNative = rethrow(native.compile);
const compileAstNative = rethrow(native.compileAst);
const createNative = rethrow(native.create);
const bracesFnNative = rethrow(native.bracesFn);
const parseNative = rethrow(native.parse);
const stringifyNative = rethrow(native.stringify);

const isAstLike = (v) => v !== null && typeof v === 'object' && 'type' in v;

/**
 * Expand the given pattern(s) or compile them to a regex-compatible
 * string, depending on `options.expand`. Non-string inputs follow the
 * reference's dispatch (create() per pattern; array flattening), with the
 * default fn's expand&&nodupes dedupe.
 *
 * G17: an array containing any non-string element is dispatched
 * per-element via `braces.create` (the reference does exactly this);
 * all-string arrays keep the single native call.
 */
const braces = (input, options) => {
  const o = nopts(options);
  if (typeof input === 'string') {
    return unpackPacked(bracesFnNative(input, o));
  }
  if (Array.isArray(input)) {
    // Indexed loop, not `every`: `every` skips holes, so a sparse array
    // reached the native call and died with an N-API type error instead
    // of the reference's `TypeError: Cannot read properties of
    // undefined (reading 'length')` (F14). A hole reads as `undefined`
    // here and takes the per-element path, where `create(undefined)`
    // throws exactly that.
    let allStrings = true;
    for (let i = 0; i < input.length; i++) {
      if (typeof input[i] !== 'string') {
        allStrings = false;
        break;
      }
    }
    if (allStrings) {
      return unpackPacked(bracesFnNative(input, o));
    }
    let output = [];
    for (const pattern of input) {
      const result = braces.create(pattern, options);
      if (Array.isArray(result)) {
        output.push(...result);
      } else {
        output.push(result);
      }
    }
    if (options && options.expand === true && options.nodupes === true) {
      output = [...new Set(output)];
    }
    return output;
  }
  const r = braces.create(input, options);
  const out = Array.isArray(r) ? r.slice() : [r];
  if (options && options.expand === true && options.nodupes === true) {
    return [...new Set(out)];
  }
  return out;
};

/**
 * Parse the given pattern into an AST.
 */
braces.parse = (input, options) => {
  const o = nopts(options);
  if (typeof input !== 'string') {
    throw new TypeError('Expected a string');
  }
  return parseNative(input, o);
};

/**
 * Create a braces string from a pattern or an AST node.
 * Non-string inputs mirror the reference: null/undefined throw reading
 * `.value`; non-AST values stringify to ''.
 */
braces.stringify = (input, options) => {
  const o = nopts(options);
  if (typeof input === 'string' || isAstLike(input)) {
    return stringifyNative(input, o);
  }
  if (input === null || input === undefined) {
    throw new TypeError(
      `Cannot read properties of ${input === null ? 'null' : 'undefined'} (reading 'value')`,
    );
  }
  return '';
};

/**
 * Compile a brace pattern into a regex-compatible, optimized string.
 * (Returns a string — the original's JSDoc claiming an array is wrong.)
 * Non-string inputs mirror the reference: null/undefined throw reading
 * `.invalid`; numbers/booleans/objects without a `type` compile to ''.
 */
braces.compile = (input, options) => {
  const o = nopts(options);
  if (typeof input === 'string') {
    return compileNative(input, o);
  }
  if (input === null || input === undefined) {
    throw new TypeError(
      `Cannot read properties of ${input === null ? 'null' : 'undefined'} (reading 'invalid')`,
    );
  }
  if (isAstLike(input)) {
    return compileAstNative(input, o);
  }
  return '';
};

/**
 * Expand a brace pattern into an array of strings.
 * Non-string inputs mirror the reference, which walks the value as an
 * AST: null/undefined/primitives throw engine TypeErrors (reproduced
 * with the current V8 wording); objects without AST shape fail reading
 * `.length` inside the walk.
 */
braces.expand = (input, options) => {
  const o = nopts(options);
  if (typeof input === 'string') {
    return unpackPacked(expandNative(input, o));
  }
  if (input === null || input === undefined) {
    throw new TypeError(
      `Cannot set properties of ${input === null ? 'null' : 'undefined'} (setting 'queue')`,
    );
  }
  const t = typeof input;
  if (t === 'number' || t === 'boolean' || t === 'bigint' || t === 'symbol') {
    throw new TypeError(`Cannot create property 'queue' on ${t} '${String(input)}'`);
  }
  if (!isAstLike(input)) {
    throw new TypeError("Cannot read properties of undefined (reading 'length')");
  }
  return unpackPacked(expandAstNative(input, o));
};

/**
 * Process a pattern and return either an expanded array
 * (if `options.expand` is true) or a compiled regex-compatible string.
 *
 * G17: mirrors the reference exactly —
 * `if (input === '' || input.length < 3) return [input]` (so short
 * strings, short arrays, and other values with `.length < 3` come back
 * wrapped), otherwise `options.expand !== true ? compile : expand`
 * (so an AST input without `expand` compiles instead of returning `''`).
 * null/undefined still throw reading `.length`.
 */
braces.create = (input, options) => {
  const o = nopts(options);
  if (typeof input === 'string') {
    const r = createNative(input, o);
    return typeof r === 'string' ? r : unpackStrings(r);
  }
  if (input === null || input === undefined) {
    throw new TypeError(
      `Cannot read properties of ${input === null ? 'null' : 'undefined'} (reading 'length')`,
    );
  }
  if (input.length < 3) {
    return [input];
  }
  if (options && options.expand === true) {
    return braces.expand(input, o);
  }
  return braces.compile(input, o);
};

/**
 * Batch expansion: expands many patterns in a single native call
 * (amortises the FFI crossing; same results as calling expand per pattern).
 */
braces.expandMany = (patterns, options) => unpackBatch(expandManyNative(patterns, nopts(options)));

module.exports = braces;
module.exports.default = braces;
