/** What arrived for documents that are not shown yet. The app may send a
 *  file's change markers just before the file itself. */
export class Early<T> {
  readonly #waiting = new Map<string, T>();

  keep(key: string, value: T): void {
    this.#waiting.set(key, value);
  }

  /** The latest value kept for `key`, once. */
  take(key: string): T | undefined {
    const value = this.#waiting.get(key);
    this.#waiting.delete(key);
    return value;
  }
}
