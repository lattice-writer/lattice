/** A file's BOM and line endings, taken off before it is read and put back when it is saved. */
export type Envelope = { bom: boolean; crlf: boolean };

export function openEnvelope(text: string): { envelope: Envelope; body: string } | null {
  const bom = text.startsWith("\uFEFF");
  const body = bom ? text.slice(1) : text;
  if (!body.includes("\r")) return { envelope: { bom, crlf: false }, body };
  // Every line ending must be CRLF; anything mixed would be rewritten on save.
  if (/\r(?!\n)|(?<!\r)\n/.test(body)) return null;
  return { envelope: { bom, crlf: true }, body: body.replace(/\r\n/g, "\n") };
}

export function closeEnvelope(body: string, envelope: Envelope): string {
  return `${envelope.bom ? "\uFEFF" : ""}${envelope.crlf ? body.replace(/\n/g, "\r\n") : body}`;
}
