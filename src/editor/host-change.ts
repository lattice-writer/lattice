import { Annotation, type Transaction } from "@codemirror/state";

/** Set by `codemirror-host` on the transactions that bring in an outside value. */
export const hostExternalChange = Annotation.define<boolean>();

/** Whether `transaction` brought in a value from outside, not the writer's editing. */
export const isHostChange = (transaction: Transaction) => Boolean(transaction.annotation(hostExternalChange));
