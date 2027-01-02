/**
 * A formula's TeX as a tree of the things a selection can take whole: symbols,
 * groups, scripted bases, structures with rows of their own. It reads just
 * enough TeX for that. Anything it cannot read for certain gives null, and the
 * formula is then selected whole.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
/* eslint-disable lingui/no-unlocalized-strings -- TeX command names, never shown */

type Token = { t: string; s: number; e: number };

/** A run of items: the whole formula, a `{…}` argument, one cell of an environment. */
export type Row = {
  items: Item[];
  /** The row's text in the source, braces included. */
  s: number;
  e: number;
  /** The same, braces excluded. */
  is: number;
  ie: number;
  /** False for an unbraced argument (`x^2`). */
  braced: boolean;
  /** The item the row belongs to; null for the whole formula. */
  owner: Item | null;
};

/** A script with a row of its own, or one written as a single mark (`'`, `²`, a command for `^\top`). */
type Script = { s: number; e: number; op?: string; row?: Row };

export type Item = {
  id: number;
  /**
   * `space` and `switch` draw nothing of their own; `empty` stands in as the base of a script that has
   * none; `shell` is a structure (a fraction, a root, an environment) with its rows.
   */
  kind: "atom" | "space" | "switch" | "empty" | "group" | "wrap" | "shell" | "scripted";
  s: number;
  e: number;
  rows: Row[];
  row: Row;
  index: number;
  /** A command that must survive the removal of what surrounds it (`\label`, `\tag`, a font switch). */
  keep?: boolean;
  /** A scripted item's base and scripts, with any `\limits` among them. */
  base?: Item;
  scripts?: Script[];
  ctl?: Token[];
  /** On a scripted item: a script written as one mark, a prime aside, is selected together with its base. */
  fused?: boolean;
  /** On a base: the scripted item it carries the scripts of. */
  host?: Item;
  command?: string;
};

export type Tree = { tex: string; top: Row; items: Item[] };

const words = (names: string) => new Set(names.split(" ").map((name) => `\\${name}`));
const FONT = words("mathbf mathrm mathit mathsf mathtt mathbb mathcal mathfrak mathscr mathnormal boldsymbol bm bold Bbb frak pmb mathbfit");
const TEXT = words("text textrm textbf textit textsf texttt textnormal textmd textup emph mbox hbox");
const ONE = words("hat bar tilde vec dot ddot dddot acute grave breve check mathring widehat widetilde widecheck overline underline overrightarrow overleftarrow overleftrightarrow underrightarrow underleftarrow overbrace underbrace overgroup undergroup overlinesegment underlinesegment boxed fbox cancel bcancel xcancel sout phantom hphantom vphantom smash mathop mathrel mathbin mathord mathopen mathclose mathpunct mathinner llap rlap clap mathllap mathrlap mathclap substack pmod pod bmod*");
const TWO = words("frac dfrac tfrac cfrac binom dbinom tbinom overset underset stackrel");
const OPAQUE = new Set(["\\operatorname", "\\operatorname*", "\\not", "\\ce", "\\pu", "\\verb"]);
const SWITCH = words("displaystyle textstyle scriptstyle scriptscriptstyle bf rm it sf tt cal sc sl tiny small normalsize large Large LARGE huge Huge scriptsize footnotesize");
const SPACE = new Set(["\\,", "\\:", "\\;", "\\!", "\\ ", "\\>", "~", "\\quad", "\\qquad", "\\enspace", "\\thinspace", "\\medspace", "\\thickspace", "\\negthinspace", "\\negmedspace", "\\negthickspace", "\\nobreakspace", "\\space", "\\nonumber", "\\notag", "\\allowbreak", "\\nobreak", "\\relax"]);
const RAW = new Set(["\\hspace", "\\hspace*", "\\label", "\\tag", "\\tag*", "\\mspace", "\\hskip", "\\mkern", "\\kern", "\\mskip"]);
const BIG = /^\\(?:big|Big|bigg|Bigg)[lrm]?$/;
/** The characters KaTeX reads as a superscript or subscript by themselves (its `unicodeSupOrSub`). */
const UNICODE_SCRIPT = /^[²³¹ʰʲ-ʸˡˢˣᴬ-ᵪᶜᶠᶻᶿ⁰-₟ⱼⱽ]/;
/** Definitions, links and commands whose arguments follow rules of their own. */
const UNREAD = /^\\(def|newcommand|renewcommand|let|gdef|global|href|url|html\w*|includegraphics|genfrac|raisebox|rule|require|mathchoice|cline|multicolumn|unicode|char)$/;
const INFIX = ["\\over", "\\choose", "\\atop", "\\above", "\\brace", "\\brack"];
const CLOSERS = ["}", "\\right", "\\end", "&", "\\\\", "\\cr", "\\middle"];

function lex(tex: string): Token[] {
  const pattern = /\\verb\*?([^a-zA-Z*\s]).*?\1|\\(?:operatorname|tag|hspace)\*(?![a-zA-Z])|\\[a-zA-Z@]+|\\[\s\S]|%[^\n]*(?:\n|$)|\s+|[\s\S][\u0300-\u036f\udc00-\udfff]*/gu;
  return [...tex.matchAll(pattern)].map((match) => ({ t: match[0], s: match.index, e: match.index + match[0].length }));
}

class Unreadable extends Error {}

/** `tex` as a tree, or null. `macros` are the project's own commands, whose bodies say how many arguments they take. */
export function parseTex(tex: string, macros: Readonly<Record<string, string>> = {}): Tree | null {
  try {
    return parse(tex, macros);
  } catch (error) {
    if (error instanceof Unreadable) return null;
    throw error;
  }
}

function parse(tex: string, macros: Readonly<Record<string, string>>): Tree {
  const tokens = lex(tex);
  const arity = new Map<string, number>();
  for (const [name, body] of Object.entries(macros)) {
    arity.set(name, Math.max(0, ...[...String(body).matchAll(/#([1-9])/g)].map((match) => Number(match[1]))));
  }
  let at = 0;
  const items: Item[] = [];
  const make = (item: Omit<Item, "id" | "row" | "index" | "rows"> & { rows?: Row[] }): Item => {
    const made = { rows: [], ...item, id: items.length } as unknown as Item;
    items.push(made);
    return made;
  };
  const blank = (t: string) => /^\s+$/.test(t) || t.startsWith("%");
  const skip = () => {
    while (at < tokens.length && blank(tokens[at]!.t)) at += 1;
  };
  const fail = () => {
    throw new Unreadable();
  };
  const need = (): Token => {
    skip();
    return tokens[at] ?? fail();
  };
  const lastEnd = () => tokens[at - 1]!.e;
  /** Whether a project command begins with a script, which then belongs to whatever stands before it. */
  const scriptCommand = (name: string, seen = new Set<string>()): boolean => {
    if (!Object.hasOwn(macros, name) || seen.has(name)) return false;
    const first = lex(String(macros[name])).find(({ t }) => !blank(t) && !SPACE.has(t) && !SWITCH.has(t))?.t ?? "";
    return first === "^" || first === "_" || first === "'" || UNICODE_SCRIPT.test(first) || scriptCommand(first, seen.add(name));
  };
  /** `{…}` or one token, taken unread. */
  const rawGroup = () => {
    const first = need();
    at += 1;
    if (first.t !== "{") return { s: first.s, e: first.e };
    for (let depth = 1; at < tokens.length; at += 1) {
      if (tokens[at]!.t === "{") depth += 1;
      else if (tokens[at]!.t === "}" && (depth -= 1) === 0) {
        at += 1;
        return { s: first.s, e: lastEnd() };
      }
    }
    return fail();
  };
  const rawOption = () => {
    const from = at;
    skip();
    if (tokens[at]?.t !== "[") {
      at = from;
      return;
    }
    while (at < tokens.length && tokens[at]!.t !== "]") at += 1;
    if (at >= tokens.length) fail();
    at += 1;
  };

  /** A command's argument as a row: `{…}`, or the one item of a single token. */
  const argument = (text: boolean): Row => {
    const first = need();
    if (first.t !== "{") {
      const only = item(text);
      return { items: [only], s: only.s, e: only.e, is: only.s, ie: only.e, braced: false, owner: null };
    }
    at += 1;
    const inner = row((t) => t === "}", text);
    const close = tokens[at] ?? fail();
    at += 1;
    return { ...inner, braced: true, s: first.s, e: close.e, is: first.e, ie: close.s };
  };

  const row = (stop: (t: string) => boolean, text: boolean): Row => {
    const made: Row = { items: [], s: tokens[at]?.s ?? tex.length, e: tex.length, is: tokens[at]?.s ?? tex.length, ie: tex.length, braced: false, owner: null };
    for (;;) {
      if (!text) skip();
      else if (tokens[at]?.t.startsWith("%")) {
        at += 1;
        continue;
      }
      const token = tokens[at];
      if (!token || stop(token.t)) {
        made.ie = made.e = token ? token.s : tex.length;
        return made;
      }
      if (CLOSERS.includes(token.t) || INFIX.includes(token.t)) fail();
      const command = !text && scriptCommand(token.t);
      const mark = !text && (token.t === "'" || UNICODE_SCRIPT.test(token.t) || command);
      const script = mark || (!text && (token.t === "^" || token.t === "_"));
      const limits = !text && (token.t === "\\limits" || token.t === "\\nolimits");
      if (!script && !limits) {
        made.items.push(item(text));
        continue;
      }
      let base = made.items.at(-1);
      if (!base || base.kind === "space" || base.kind === "switch") {
        base = make({ kind: "empty", s: token.s, e: token.s });
        made.items.push(base);
      }
      let scripted = base;
      if (base.kind !== "scripted") {
        scripted = make({ kind: "scripted", base, scripts: [], ctl: [], s: base.s, e: base.e });
        base.host = scripted;
        made.items[made.items.length - 1] = scripted;
      }
      at += 1;
      if (limits) scripted.ctl!.push(token);
      else if (mark) {
        for (let index = 0; command && index < (arity.get(token.t) ?? 0); index += 1) rawGroup();
        scripted.scripts!.push({ s: token.s, e: lastEnd() });
        // A prime is the exception: its letter may be taken without it.
        if (token.t !== "'") scripted.fused = true;
      } else {
        const inner = argument(false);
        scripted.scripts!.push({ s: token.s, e: inner.e, row: inner, op: token.t });
        scripted.rows.push(inner);
      }
      scripted.e = lastEnd();
    }
  };

  const item = (text: boolean): Item => {
    const token = (text ? tokens[at] : need()) ?? fail();
    const t = token.t;
    at += 1;
    const whole = (kind: Item["kind"], rows: Row[] = [], extra: Partial<Item> = {}) =>
      make({ kind, rows, s: token.s, e: lastEnd(), command: t, ...extra });
    if (t === "{") {
      const inner = row((other) => other === "}", text);
      const close = tokens[at] ?? fail();
      at += 1;
      return whole("group", [{ ...inner, braced: true, s: token.s, e: close.e, is: token.e, ie: close.s }]);
    }
    if (text && /^\s+$/.test(t)) return whole("space");
    if (text && t === "$") fail();
    if (SPACE.has(t)) return whole("space");
    if (RAW.has(t)) {
      if (/skip|kern/.test(t)) {
        if (tokens[at]?.t === "{") rawGroup();
        else {
          skip();
          while (/^[-+.\d\s]$|^[a-z]$/.test(tokens[at]?.t ?? "")) at += 1;
        }
      } else rawGroup();
      return whole("space", [], { keep: t === "\\label" || t.startsWith("\\tag") });
    }
    if (arity.has(t)) {
      for (let index = 0; index < arity.get(t)!; index += 1) rawGroup();
      return whole("atom");
    }
    if (SWITCH.has(t)) return whole("switch", [], { keep: true });
    if (t === "\\color") {
      rawGroup();
      return whole("switch", [], { keep: true });
    }
    if (t === "\\textcolor" || t === "\\colorbox") {
      rawGroup();
      return whole("wrap", [argument(t === "\\colorbox")]);
    }
    if (FONT.has(t)) return whole("wrap", [argument(false)]);
    if (TEXT.has(t)) return whole("wrap", [argument(true)]);
    if (ONE.has(t)) return whole("shell", [argument(t === "\\fbox")]);
    if (TWO.has(t)) {
      if (t === "\\cfrac") rawOption();
      const first = argument(false);
      return whole("shell", [first, argument(false)]);
    }
    if (t === "\\sqrt" || /^\\x(left|right|Left|Right|lefright)/.test(t)) {
      const from = at;
      skip();
      let index: Row | null = null;
      if (tokens[at]?.t === "[") {
        const open = tokens[at]!;
        at += 1;
        const inner = row((other) => other === "]", false);
        const close = tokens[at] ?? fail();
        at += 1;
        index = { ...inner, braced: true, s: open.s, e: close.e, is: open.e, ie: close.s };
      } else at = from;
      const body = argument(false);
      return whole("shell", index ? [index, body] : [body]);
    }
    if (OPAQUE.has(t)) {
      if (t !== "\\verb") rawGroup();
      return whole("atom");
    }
    if (BIG.test(t)) {
      skip();
      at += 1;
      return whole("atom");
    }
    if (t === "\\left") {
      skip();
      at += 1;
      const rows: Row[] = [];
      for (;;) {
        rows.push(row((other) => other === "\\right" || other === "\\middle", false));
        const close = tokens[at] ?? fail();
        at += 1;
        skip();
        at += 1;
        if (close.t === "\\right") break;
      }
      return whole("shell", rows);
    }
    if (t === "\\begin") {
      const name = rawGroup();
      if (/^\{(array|darray|subarray|alignedat|alignat\*?)\}$/.test(tex.slice(name.s, name.e))) {
        rawOption();
        rawGroup();
      } else rawOption();
      const rows: Row[] = [];
      for (;;) {
        skip();
        while (tokens[at]?.t === "\\hline" || tokens[at]?.t === "\\hdashline") {
          at += 1;
          skip();
        }
        rows.push(row((other) => other === "&" || other === "\\\\" || other === "\\cr" || other === "\\end", false));
        const close = tokens[at] ?? fail();
        at += 1;
        if (close.t === "\\\\") rawOption();
        if (close.t === "\\end") {
          rawGroup();
          break;
        }
      }
      return whole("shell", rows);
    }
    if (UNREAD.test(t)) fail();
    return make({ kind: "atom", s: token.s, e: token.e, command: t });
  };

  const top = row(() => false, false);
  top.s = top.is = 0;
  top.e = top.ie = tex.length;
  const adopt = (of: Row, owner: Item | null) => {
    of.owner = owner;
    of.items.forEach((child, index) => {
      child.row = of;
      child.index = index;
      if (child.base) {
        child.base.row = of;
        child.base.index = index;
        for (const inner of child.base.rows) adopt(inner, child.base);
      }
      for (const inner of child.rows) adopt(inner, child);
    });
  };
  adopt(top, null);
  return { tex, top, items };
}

/**
 * The same formula with every item wrapped in `\htmlData{i=…}`: drawn only so
 * that each drawn symbol can be traced back to the item that wrote it.
 */
export function markedTex(tree: Tree): string {
  const { tex } = tree;
  const rowText = (row: Row) => {
    let out = "";
    let at = row.is;
    for (const item of row.items) {
      out += tex.slice(at, item.s) + wrap(item);
      at = item.e;
    }
    return out + tex.slice(at, row.ie);
  };
  /** An item's own text, the items of its rows marked. An unbraced argument gets braces, which its mark needs. */
  const body = (item: Item) => {
    let out = "";
    let at = item.s;
    for (const row of item.rows) {
      out += tex.slice(at, row.braced ? row.is : row.s) + (row.braced ? rowText(row) : `{${rowText(row)}}`);
      at = row.braced ? row.ie : row.e;
    }
    return out + tex.slice(at, item.e);
  };
  const wrap = (item: Item): string => {
    if (item.kind === "space" || item.kind === "switch" || item.kind === "empty") return tex.slice(item.s, item.e);
    if (item.kind !== "scripted") return `\\htmlData{i=${item.id}}{${body(item)}}`;
    // The base stays bare: TeX looks at what it is to place the scripts.
    const base = item.base!;
    let out = base.kind === "empty" ? "" : body(base);
    let at = base.e;
    const parts: Script[] = [...item.scripts!, ...item.ctl!.map(({ s, e }) => ({ s, e }))];
    for (const part of parts.sort((left, right) => left.s - right.s)) {
      out += tex.slice(at, part.s) + (part.row ? `${part.op}{${rowText(part.row)}}` : tex.slice(part.s, part.e));
      at = part.e;
    }
    return `\\htmlData{i=${item.id}}{${out}}`;
  };
  return rowText(tree.top);
}
