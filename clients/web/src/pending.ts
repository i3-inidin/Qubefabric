// Knows whether the page still waits for an answer.

let open = 0;

/** Counts an answer as expected until it is there. */
export async function expect<T>(answer: Promise<T>): Promise<T> {
  open += 1;
  try {
    return await answer;
  } finally {
    open -= 1;
  }
}

/** Waits until every answer is there and has found its place on the page. */
export async function settled(): Promise<void> {
  do {
    await new Promise((done) => setTimeout(done, 20));
  } while (open > 0);
}
