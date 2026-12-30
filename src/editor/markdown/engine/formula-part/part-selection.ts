/**
 * A selection that ends inside a formula. A formula is one atom in the
 * document, so the selection covers it and says which piece of its TeX is
 * meant: copy takes that piece, delete removes it, and the drawn highlight
 * stays on its symbols.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as ProseMirrorNode, Slice } from "@tiptap/pm/model";
import { NodeSelection, Selection, TextSelection, type SelectionBookmark, type Transaction } from "@tiptap/pm/state";
import { Transform, type Mappable } from "@tiptap/pm/transform";
import { copiedTex, remainder, type Formula, type Reading } from "./formula-glyphs";
import { pieceBetween, type End, type Piece } from "./tex-piece";

/** A formula a selection ends in, as it was read off the page. */
export type ReadFormula = { reading: Reading; formula: Formula };

/** One formula the selection takes only a piece of. */
export type Part = ReadFormula & { pos: number; piece: Piece };

/** Where a drag starts or stands: a place in the text, or a symbol of the formula at `pos`. */
export type Point = { pos: number; inside?: ReadFormula & { end: End } | "whole" };

export const isFormula = (node: ProseMirrorNode | null | undefined) =>
  node?.type.name === "latticeMath" || node?.type.name === "latticeMathBlock";

function retex(transform: Transform, pos: number, attrs: { tex: string; source?: null }) {
  transform.setNodeMarkup(pos, null, { ...transform.doc.nodeAt(pos)!.attrs, ...attrs });
}

/**
 * The end of a selection that runs out of a formula on one side: its first or last item. Not its first or
 * last drawn symbol, since a fraction draws its denominator first.
 */
function outerEnd(reading: Reading, side: "first" | "last"): End {
  const { items } = reading.tree.top;
  const item = items[side === "first" ? 0 : items.length - 1]!;
  // A drag that enters at a script's base takes the base alone.
  return { item, onBase: side === "first" && item.kind === "scripted" };
}

export class PartSelection extends Selection {
  constructor($anchor: Selection["$anchor"], $head: Selection["$head"], readonly parts: readonly Part[]) {
    super($anchor, $head);
  }

  /** The document with each partial formula holding only its selected piece; positions are unchanged. */
  patched(doc: ProseMirrorNode): ProseMirrorNode {
    const transform = new Transform(doc);
    // The authored source would say the whole formula.
    for (const part of this.parts) retex(transform, part.pos, { tex: copiedTex(part.reading, part.piece), source: null });
    return transform.doc;
  }

  override content(): Slice {
    return this.patched(this.$anchor.doc).slice(this.from, this.to, true);
  }

  /** What each partial formula keeps once its piece is gone, or null when one would not stay whole. */
  removal(): { part: Part; rest: string }[] | null {
    const kept: { part: Part; rest: string }[] = [];
    for (const part of this.parts) {
      const rest = remainder(part.reading, part.piece, part.formula);
      if (rest === null) return null;
      if (rest !== "all") kept.push({ part, rest: rest.tex });
    }
    return kept;
  }

  override replace(tr: Transaction, content?: Slice) {
    // With no formula taken in part, this is a text range like any other.
    if (!this.parts.length) return void Selection.prototype.replace.call(this, tr, content);
    if (content?.size) {
      // Nothing typed or inserted takes the place of part of an atom: it goes after the selection.
      tr.replace(this.to, this.to, content);
      return;
    }
    const kept = this.removal();
    if (!kept) return;
    const steps = tr.steps.length;
    let { from, to } = this;
    for (const { part, rest } of kept) {
      // The source stays: the writer keeps its delimiters (`\[…\]`) around the new TeX.
      retex(tr, part.pos, { tex: rest });
      if (part.pos === this.from) from = part.pos + 1;
      if (part.pos + 1 === this.to) to = part.pos;
    }
    if (to > from) tr.delete(from, to);
    const caret = tr.mapping.slice(steps).map(Math.min(from, to === this.from ? to : from));
    tr.setSelection(TextSelection.near(tr.doc.resolve(caret)));
  }

  override replaceWith(tr: Transaction, node: ProseMirrorNode) {
    if (!this.parts.length) return void Selection.prototype.replaceWith.call(this, tr, node);
    tr.insert(this.to, node);
  }

  override map(doc: ProseMirrorNode, mapping: Mappable): Selection {
    const $anchor = doc.resolve(mapping.map(this.anchor));
    const $head = doc.resolve(mapping.map(this.head));
    const parts = this.parts.map((part) => ({ ...part, pos: mapping.map(part.pos, 1) }));
    const same = parts.every((part) => {
      const node = doc.nodeAt(part.pos);
      return isFormula(node) && node!.attrs.tex === part.formula.tex;
    });
    return same ? new PartSelection($anchor, $head, parts) : TextSelection.between($anchor, $head);
  }

  override eq(other: Selection): boolean {
    return other instanceof PartSelection && other.anchor === this.anchor && other.head === this.head && other.parts.length === this.parts.length
      && other.parts.every((part, index) => {
        const mine = this.parts[index]!;
        return part.pos === mine.pos && part.piece.from === mine.piece.from && part.piece.to === mine.piece.to;
      });
  }

  override toJSON() {
    return { type: "text", anchor: this.anchor, head: this.head };
  }

  override getBookmark(): SelectionBookmark {
    return TextSelection.between(this.$anchor, this.$head).getBookmark();
  }
}

// Everything that works on a text range (the toolbar, the drawn highlight, comments) works on this one.
// Inherited through the prototype because TextSelection's constructor warns about an end outside a line of
// text, which a display formula's end is.
Object.setPrototypeOf(PartSelection.prototype, TextSelection.prototype);

/** The selection from `anchor` to `head`, as a drag between them means it. */
export function selectionBetween(doc: ProseMirrorNode, anchor: Point, head: Point): Selection {
  const part = (pos: number, at: ReadFormula, a: End, b: End): Part[] => {
    const piece = pieceBetween(at.reading.tree, a, b);
    return piece.whole ? [] : [{ reading: at.reading, formula: at.formula, pos, piece }];
  };
  const made = ($anchor: number, $head: number, parts: Part[]): Selection => {
    const from = doc.resolve($anchor);
    const to = doc.resolve($head);
    if (!parts.length && from.parent.inlineContent && to.parent.inlineContent) return new TextSelection(from, to);
    return new PartSelection(from, to, parts);
  };
  if (anchor.inside && head.inside && anchor.pos === head.pos) {
    const parts = anchor.inside === "whole" || head.inside === "whole" ? [] : part(anchor.pos, anchor.inside, anchor.inside.end, head.inside.end);
    const node = doc.nodeAt(anchor.pos)!;
    if (!parts.length && !node.isInline) return NodeSelection.create(doc, anchor.pos);
    return made(anchor.pos, anchor.pos + node.nodeSize, parts);
  }
  // A formula and the text right before it share a position; the text comes first.
  const forward = anchor.pos < head.pos || (anchor.pos === head.pos && !anchor.inside);
  const [left, right] = forward ? [anchor, head] : [head, anchor];
  const parts: Part[] = [];
  const from = left.pos;
  let to = right.pos;
  if (left.inside && left.inside !== "whole") parts.push(...part(left.pos, left.inside, left.inside.end, outerEnd(left.inside.reading, "last")));
  if (right.inside) {
    to = right.pos + doc.nodeAt(right.pos)!.nodeSize;
    if (right.inside !== "whole") parts.push(...part(right.pos, right.inside, outerEnd(right.inside.reading, "first"), right.inside.end));
  }
  if (!parts.length && !left.inside && !right.inside) return TextSelection.between(doc.resolve(anchor.pos), doc.resolve(head.pos));
  return made(forward ? from : to, forward ? to : from, parts);
}
