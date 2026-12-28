/** Whether two arrays hold the same items in the same order, each compared with `===`. */
export function sameItems<T>(left: readonly T[], right: readonly T[]): boolean {
  return left.length === right.length && left.every((item, index) => item === right[index]);
}

/** Whether two plain JSON values serialize the same: key order counts, as it does on disk. */
export function jsonEqual(left: unknown, right: unknown): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

const sortedKeys = (_key: string, value: unknown) =>
  value && typeof value === "object" && !Array.isArray(value)
    ? Object.fromEntries(Object.entries(value).sort(([left], [right]) => (left < right ? -1 : 1)))
    : value;

/** Whether two plain JSON values hold the same data, whatever order their keys were written in. */
export function sameJsonData(left: unknown, right: unknown): boolean {
  return JSON.stringify(left, sortedKeys) === JSON.stringify(right, sortedKeys);
}

/** Whether two names are the same once case is set aside (`left` may be missing). */
export function sameIgnoringCase(left: string | undefined, right: string): boolean {
  return left?.toLocaleLowerCase() === right.toLocaleLowerCase();
}
